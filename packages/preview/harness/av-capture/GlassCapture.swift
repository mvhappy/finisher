// The macOS glass capture (6F Task 24, #810; `README.md` here): ScreenCaptureKit on the player
// window, its video and the system's audio on the host clock (`mach_absolute_time`, as
// nanoseconds: the clock Node's `process.hrtime` and Chromium's `performance.now()` count on
// macOS). Every video sample gives its presentation timestamp, the window server's display time
// and the mean luma of each named region; every audio buffer its presentation timestamp and its
// first channel's samples, appended to `audio.f32` (mono float32, little-endian). Raw data only:
// the analysis is `../glass.ts`, so it can be redone. Test tooling, never shipped.
//
//   swiftc -O -swift-version 5 -o fin-glass-capture GlassCapture.swift
//   fin-glass-capture check [--title T] [--pid P]
//   fin-glass-capture capture --title T [--pid P] --out DIR [--seconds S] [--fps F]
//                             [--region name:x,y,w,h]... [--video display|window] [--audio display|window]
//   fin-glass-capture clock
//
// `check` prints one JSON line (Screen Recording access, the session's lock, the display's sleep,
// and the window and what covers it when one is named) and exits 0 only when a capture can run.
// `capture` writes `capture.ndjson` and `audio.f32` in DIR, prints `{"type":"ready"}` on stdout once
// the streams run, and stops after S seconds or on SIGINT/SIGTERM. It holds a display-sleep
// assertion while it runs and stops with exit 3 if the session locks or the display sleeps.
// Regions are in points from the window's top-left corner.
//
// `--video display` (the default) captures the display's composite with only this window in it,
// cropped to the window: its timestamps are the display's refreshes. `--video window` is the
// window's own surface (`desktopIndependentWindow`), stamped when the window server takes it, off
// the refresh grid by a few ms. `--audio display` (the default) is the display's whole output on a
// second stream; `--audio window` is the window's app only, which for Chromium is silent (its audio
// plays in a helper process). README.md has the measurements behind both defaults.
import AppKit
import CoreMedia
import CoreVideo
import Foundation
import IOKit.pwr_mgt
import ScreenCaptureKit

// MARK: - Output

func hostNs() -> UInt64 { clock_gettime_nsec_np(CLOCK_UPTIME_RAW) }

var timebase: mach_timebase_info_data_t = {
  var t = mach_timebase_info_data_t()
  mach_timebase_info(&t)
  return t
}()

func ticksToNs(_ ticks: UInt64) -> UInt64 { ticks &* UInt64(timebase.numer) / UInt64(timebase.denom) }

func cmNs(_ t: CMTime) -> Int64? {
  guard t.isValid, t.isNumeric else { return nil }
  return CMTimeConvertScale(t, timescale: 1_000_000_000, method: .roundHalfAwayFromZero).value
}

func jsonLine(_ o: [String: Any]) -> String {
  let d = try! JSONSerialization.data(withJSONObject: o, options: [.sortedKeys])
  return String(data: d, encoding: .utf8)!
}

func say(_ o: [String: Any]) {
  FileHandle.standardOutput.write((jsonLine(o) + "\n").data(using: .utf8)!)
}

func fail(_ message: String, code: Int32 = 1) -> Never {
  FileHandle.standardError.write("fin-glass-capture: \(message)\n".data(using: .utf8)!)
  say(["type": "error", "message": message])
  exit(code)
}

// MARK: - Arguments

struct Region {
  let name: String
  let rect: CGRect
}

struct Args {
  var command = ""
  var title: String?
  var pid: pid_t?
  var out: String?
  var seconds: Double = 0
  var fps: Double?
  var regions: [Region] = []
  var audio = "display"
  var video = "display"
}

func parseArgs() -> Args {
  var a = Args()
  var it = CommandLine.arguments.dropFirst().makeIterator()
  guard let cmd = it.next() else { fail("usage: fin-glass-capture check|capture [options] (see GlassCapture.swift)") }
  a.command = cmd
  func value(_ flag: String) -> String {
    guard let v = it.next() else { fail("\(flag) needs a value") }
    return v
  }
  while let f = it.next() {
    switch f {
    case "--title": a.title = value(f)
    case "--pid": a.pid = pid_t(value(f)) ?? { fail("--pid: not a number") }()
    case "--out": a.out = value(f)
    case "--seconds": a.seconds = Double(value(f)) ?? { fail("--seconds: not a number") }()
    case "--fps": a.fps = Double(value(f)) ?? { fail("--fps: not a number") }()
    case "--audio":
      a.audio = value(f)
      if a.audio != "window" && a.audio != "display" { fail("--audio is window or display") }
    case "--video":
      a.video = value(f)
      if a.video != "window" && a.video != "display" { fail("--video is window or display") }
    case "--region":
      let v = value(f)
      let parts = v.split(separator: ":", maxSplits: 1)
      let nums = parts.count == 2 ? parts[1].split(separator: ",").compactMap { Double($0) } : []
      guard nums.count == 4, nums[2] > 0, nums[3] > 0 else { fail("--region is name:x,y,w,h (points), got \(v)") }
      a.regions.append(Region(name: String(parts[0]), rect: CGRect(x: nums[0], y: nums[1], width: nums[2], height: nums[3])))
    default: fail("unknown option \(f)")
    }
  }
  return a
}

// MARK: - The session and the window

struct SessionState {
  let screenRecording: Bool
  let locked: Bool
  let onConsole: Bool
  let displayAsleep: Bool
  var dict: [String: Any] { ["screenRecording": screenRecording, "locked": locked, "onConsole": onConsole, "displayAsleep": displayAsleep] }
  var problem: String? {
    if !screenRecording { return "Screen Recording permission is missing for the process that runs this tool (System Settings > Privacy & Security > Screen & System Audio Recording: allow the terminal or agent app, then restart it)" }
    if locked { return "the session is locked: unlock the Mac and keep it unlocked for the run" }
    if !onConsole { return "the session is not on the console (fast user switching or a remote login): log in at the Mac" }
    if displayAsleep { return "the display is asleep: wake it and keep it awake for the run" }
    return nil
  }
}

func sessionState(display: CGDirectDisplayID = CGMainDisplayID()) -> SessionState {
  let d = (CGSessionCopyCurrentDictionary() as? [String: Any]) ?? [:]
  return SessionState(
    screenRecording: CGPreflightScreenCaptureAccess(),
    locked: (d["CGSSessionScreenIsLocked"] as? Bool) ?? false,
    onConsole: (d[kCGSessionOnConsoleKey as String] as? Bool) ?? false,
    displayAsleep: CGDisplayIsAsleep(display) != 0)
}

func findWindow(_ content: SCShareableContent, title: String?, pid: pid_t?) -> SCWindow? {
  let matches = content.windows.filter { w in
    (title == nil || (w.title ?? "").contains(title!)) && (pid == nil || w.owningApplication?.processID == pid) && w.windowLayer == 0
  }
  return matches.max { $0.frame.width * $0.frame.height < $1.frame.width * $1.frame.height }
}

/** The on-screen windows above `w` that overlap it (normal and floating layers; the menu bar and Dock never do). */
func coveringWindows(_ w: SCWindow) -> [[String: Any]] {
  guard let list = CGWindowListCopyWindowInfo([.optionOnScreenAboveWindow, .excludeDesktopElements], w.windowID) as? [[String: Any]] else { return [] }
  let ownPid = w.owningApplication?.processID
  return list.compactMap { info in
    let layer = info[kCGWindowLayer as String] as? Int ?? 0
    let alpha = info[kCGWindowAlpha as String] as? Double ?? 1
    let pid = info[kCGWindowOwnerPID as String] as? pid_t
    guard layer < 20, alpha > 0, pid != ownPid,
      let b = info[kCGWindowBounds as String] as? [String: Any], let r = CGRect(dictionaryRepresentation: b as CFDictionary),
      r.intersects(w.frame)
    else { return nil }
    return ["owner": info[kCGWindowOwnerName as String] as? String ?? "?", "layer": layer]
  }
}

func displayOf(_ w: SCWindow, _ content: SCShareableContent) -> SCDisplay? {
  let c = CGPoint(x: w.frame.midX, y: w.frame.midY)
  return content.displays.first { $0.frame.contains(c) } ?? content.displays.first
}

func screenOf(_ d: SCDisplay) -> NSScreen? {
  NSScreen.screens.first { ($0.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value == d.displayID }
}

func windowDict(_ w: SCWindow) -> [String: Any] {
  ["id": w.windowID, "title": w.title ?? "", "pid": w.owningApplication?.processID ?? -1, "app": w.owningApplication?.applicationName ?? "",
   "frame": [w.frame.origin.x, w.frame.origin.y, w.frame.width, w.frame.height], "onScreen": w.isOnScreen]
}

// MARK: - Capture

/** The mean Rec. 709 luma (full range, 0–255) of `rect` (pixels) of a BGRA buffer, every `step`th pixel. */
func meanLuma(_ px: CVPixelBuffer, _ rect: CGRect, step: Int = 2) -> Double? {
  let w = CVPixelBufferGetWidth(px)
  let h = CVPixelBufferGetHeight(px)
  let x0 = max(0, Int(rect.minX)), y0 = max(0, Int(rect.minY))
  let x1 = min(w, Int(rect.maxX)), y1 = min(h, Int(rect.maxY))
  guard x1 > x0, y1 > y0 else { return nil }
  CVPixelBufferLockBaseAddress(px, .readOnly)
  defer { CVPixelBufferUnlockBaseAddress(px, .readOnly) }
  guard let base = CVPixelBufferGetBaseAddress(px) else { return nil }
  let stride = CVPixelBufferGetBytesPerRow(px)
  let p = base.assumingMemoryBound(to: UInt8.self)
  var sum = 0.0
  var n = 0
  var y = y0
  while y < y1 {
    var x = x0
    let row = p + y * stride
    while x < x1 {
      let q = row + x * 4  // B, G, R, A
      sum += 0.0722 * Double(q[0]) + 0.7152 * Double(q[1]) + 0.2126 * Double(q[2])
      n += 1
      x += step
    }
    y += step
  }
  return n == 0 ? nil : sum / Double(n)
}

final class Capture: NSObject, SCStreamOutput, SCStreamDelegate, @unchecked Sendable {
  let queue = DispatchQueue(label: "fin.glass.capture")
  let log: FileHandle
  let pcm: FileHandle
  let regions: [Region]
  let windowSize: CGSize
  var pending = Data()
  var samples: Int64 = 0
  var frames = 0
  var audioBuffers = 0
  var onError: ((String) -> Void)?
  /** Set on `queue` once the files are closed: a late sample buffer is dropped, never written. */
  var closed = false

  init(dir: URL, regions: [Region], windowSize: CGSize) throws {
    let fm = FileManager.default
    try fm.createDirectory(at: dir, withIntermediateDirectories: true)
    for name in ["capture.ndjson", "audio.f32"] {
      let u = dir.appendingPathComponent(name)
      if fm.fileExists(atPath: u.path) { try fm.removeItem(at: u) }
      fm.createFile(atPath: u.path, contents: nil)
    }
    log = try FileHandle(forWritingTo: dir.appendingPathComponent("capture.ndjson"))
    pcm = try FileHandle(forWritingTo: dir.appendingPathComponent("audio.f32"))
    self.regions = regions
    self.windowSize = windowSize
  }

  /** On `queue` only. */
  func write(_ o: [String: Any]) {
    if closed { return }
    pending.append((jsonLine(o) + "\n").data(using: .utf8)!)
    if pending.count > 64 * 1024 { flush() }
  }

  func flush() {
    if !pending.isEmpty { log.write(pending) }
    pending.removeAll(keepingCapacity: true)
  }

  func stream(_ stream: SCStream, didOutputSampleBuffer sb: CMSampleBuffer, of type: SCStreamOutputType) {
    let arrival = hostNs()
    guard !closed, sb.isValid, let pts = cmNs(sb.presentationTimeStamp) else { return }
    switch type {
    case .screen: video(sb, pts: pts, arrival: arrival)
    case .audio: audio(sb, pts: pts, arrival: arrival)
    default: return
    }
  }

  func video(_ sb: CMSampleBuffer, pts: Int64, arrival: UInt64) {
    guard let atts = CMSampleBufferGetSampleAttachmentsArray(sb, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]], let info = atts.first,
      let raw = info[.status] as? Int, let status = SCFrameStatus(rawValue: raw)
    else { return }
    guard status == .complete || status == .started, let px = sb.imageBuffer else { return }
    let bw = Double(CVPixelBufferGetWidth(px)), bh = Double(CVPixelBufferGetHeight(px))
    let sx = bw / Double(windowSize.width), sy = bh / Double(windowSize.height)
    var luma: [String: Any] = [:]
    if regions.isEmpty {
      luma["window"] = meanLuma(px, CGRect(x: 0, y: 0, width: bw, height: bh), step: 8) ?? NSNull()
    }
    for r in regions {
      let rect = CGRect(x: r.rect.minX * sx, y: r.rect.minY * sy, width: r.rect.width * sx, height: r.rect.height * sy)
      luma[r.name] = meanLuma(px, rect) ?? NSNull()
    }
    var o: [String: Any] = ["type": "video", "ptsNs": pts, "arrivalNs": arrival, "luma": luma, "status": raw, "size": [Int(bw), Int(bh)]]
    if let d = info[.displayTime] as? UInt64 { o["displayNs"] = ticksToNs(d) }
    frames += 1
    write(o)
  }

  func audio(_ sb: CMSampleBuffer, pts: Int64, arrival: UInt64) {
    guard let fmt = sb.formatDescription, let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(fmt)?.pointee else { return }
    let isFloat = asbd.mFormatFlags & kAudioFormatFlagIsFloat != 0
    let nonInterleaved = asbd.mFormatFlags & kAudioFormatFlagIsNonInterleaved != 0
    let channels = Int(asbd.mChannelsPerFrame)
    var mono: [Float] = []
    do {
      try sb.withAudioBufferList { abl, _ in
        guard let first = abl.first, let data = first.mData else { return }
        let stride = nonInterleaved ? 1 : max(1, channels)
        if isFloat && asbd.mBitsPerChannel == 32 {
          let n = Int(first.mDataByteSize) / 4
          let p = data.assumingMemoryBound(to: Float.self)
          mono = Swift.stride(from: 0, to: n, by: stride).map { p[$0] }
        } else if asbd.mBitsPerChannel == 16 {
          let n = Int(first.mDataByteSize) / 2
          let p = data.assumingMemoryBound(to: Int16.self)
          mono = Swift.stride(from: 0, to: n, by: stride).map { Float(p[$0]) / 32768 }
        }
      }
    } catch {
      return
    }
    guard !mono.isEmpty else { return }
    mono.withUnsafeBufferPointer { pcm.write(Data(buffer: $0)) }
    var peak: Float = 0
    for v in mono { peak = max(peak, abs(v)) }
    write(["type": "audio", "ptsNs": pts, "arrivalNs": arrival, "offset": samples, "frames": mono.count, "rate": asbd.mSampleRate, "channels": channels, "peak": Double(peak)])
    samples += Int64(mono.count)
    audioBuffers += 1
  }

  func stream(_ stream: SCStream, didStopWithError error: Error) {
    onError?("the capture stream stopped: \(error.localizedDescription)")
  }
}

// MARK: - Commands

func check(_ a: Args) async {
  let s = sessionState()
  var o: [String: Any] = ["type": "check", "hostNs": hostNs()].merging(s.dict) { $1 }
  var problem = s.problem
  if problem == nil, a.title != nil || a.pid != nil {
    do {
      let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
      if let w = findWindow(content, title: a.title, pid: a.pid) {
        o["window"] = windowDict(w)
        let covers = coveringWindows(w)
        o["coveredBy"] = covers
        if let d = displayOf(w, content), let screen = screenOf(d) { o["refreshHz"] = screen.maximumFramesPerSecond }
        if !covers.isEmpty { problem = "the player window is covered by other windows: \(covers.map { $0["owner"] as? String ?? "?" }.joined(separator: ", "))" }
      } else {
        problem = "no on-screen window titled \(a.title ?? "(any)")\(a.pid.map { " of pid \($0)" } ?? "")"
      }
    } catch {
      problem = "ScreenCaptureKit refused to list windows: \(error.localizedDescription) (Screen Recording permission?)"
    }
  }
  o["ok"] = problem == nil
  if let p = problem { o["problem"] = p }
  say(o)
  exit(problem == nil ? 0 : 2)
}

var keep: [AnyObject] = []

func capture(_ a: Args) async {
  guard let out = a.out else { fail("capture needs --out DIR") }
  guard a.title != nil || a.pid != nil else { fail("capture needs --title or --pid") }
  if let p = sessionState().problem { fail(p, code: 2) }
  let content: SCShareableContent
  do { content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true) } catch {
    fail("ScreenCaptureKit refused to list windows: \(error.localizedDescription) (Screen Recording permission?)", code: 2)
  }
  guard let w = findWindow(content, title: a.title, pid: a.pid) else { fail("no on-screen window titled \(a.title ?? "(any)")", code: 2) }
  let covers = coveringWindows(w)
  if !covers.isEmpty { fail("the player window is covered by other windows: \(covers.map { $0["owner"] as? String ?? "?" }.joined(separator: ", "))", code: 2) }
  guard let display = displayOf(w, content) else { fail("the player window is on no display", code: 2) }
  let screen = screenOf(display)
  let refresh = a.fps ?? Double(screen?.maximumFramesPerSecond ?? 60)
  let scale = screen?.backingScaleFactor ?? 2
  let cap: Capture
  do { cap = try Capture(dir: URL(fileURLWithPath: out), regions: a.regions, windowSize: w.frame.size) } catch { fail("cannot write \(out): \(error.localizedDescription)") }

  let config = SCStreamConfiguration()
  config.width = Int(w.frame.width * scale)
  config.height = Int(w.frame.height * scale)
  config.pixelFormat = kCVPixelFormatType_32BGRA
  // Half a refresh: never the limit (frames come only when the window changes), so no refresh is
  // dropped when the capture's clock and the display's beat against each other.
  config.minimumFrameInterval = CMTime(value: 1_000_000, timescale: CMTimeScale(2 * refresh * 1_000_000))
  config.queueDepth = 8
  config.showsCursor = false
  config.capturesAudio = a.audio == "window"
  config.sampleRate = 48_000
  config.channelCount = 1
  config.excludesCurrentProcessAudio = true
  // `window`: the window's own surface (`desktopIndependentWindow`), stamped when the window
  // server takes it. `display`: the display's composite with only this window in it, cropped to
  // the window, stamped by the display's frames.
  let filter: SCContentFilter
  if a.video == "display" {
    filter = SCContentFilter(display: display, including: [w])
    config.sourceRect = w.frame.offsetBy(dx: -display.frame.minX, dy: -display.frame.minY)
  } else {
    filter = SCContentFilter(desktopIndependentWindow: w)
  }
  let stream = SCStream(filter: filter, configuration: config, delegate: cap)
  var streams = [stream]
  do {
    try stream.addStreamOutput(cap, type: .screen, sampleHandlerQueue: cap.queue)
    if a.audio == "window" { try stream.addStreamOutput(cap, type: .audio, sampleHandlerQueue: cap.queue) }
    if a.audio == "display" {
      // All of the system's output, on a second stream of the same host clock.
      let ac = SCStreamConfiguration()
      ac.width = 2
      ac.height = 2
      ac.minimumFrameInterval = CMTime(value: 1, timescale: 1)
      ac.capturesAudio = true
      ac.sampleRate = 48_000
      ac.channelCount = 1
      ac.excludesCurrentProcessAudio = true
      let s2 = SCStream(filter: SCContentFilter(display: display, excludingWindows: []), configuration: ac, delegate: cap)
      try s2.addStreamOutput(cap, type: .audio, sampleHandlerQueue: cap.queue)
      streams.append(s2)
    }
  } catch { fail("cannot add the stream outputs: \(error.localizedDescription)") }

  var assertion: IOPMAssertionID = 0
  IOPMAssertionCreateWithName(kIOPMAssertionTypePreventUserIdleDisplaySleep as CFString, IOPMAssertionLevel(kIOPMAssertionLevelOn), "Finisher glass capture" as CFString, &assertion)

  let start: [String: Any] = [
    "type": "start", "hostNs": hostNs(), "window": windowDict(w), "refreshHz": refresh, "scale": scale, "audio": a.audio, "video": a.video,
    "regions": a.regions.map { ["name": $0.name, "rect": [$0.rect.minX, $0.rect.minY, $0.rect.width, $0.rect.height]] },
    "timebase": [timebase.numer, timebase.denom], "os": ProcessInfo.processInfo.operatingSystemVersionString,
    "display": ["id": display.displayID, "width": display.width, "height": display.height, "name": screen?.localizedName ?? ""],
  ]
  cap.queue.sync { cap.write(start) }

  var stopping = false
  func stop(_ code: Int32, _ reason: String) {
    if stopping { return }
    stopping = true
    Task {
      for s in streams { try? await s.stopCapture() }
      cap.queue.sync {
        cap.write(["type": "stop", "hostNs": hostNs(), "reason": reason, "frames": cap.frames, "audioBuffers": cap.audioBuffers, "samples": cap.samples])
        cap.flush()
        cap.closed = true
        try? cap.log.close()
        try? cap.pcm.close()
      }
      IOPMAssertionRelease(assertion)
      say(["type": "stopped", "reason": reason, "frames": cap.frames, "audioBuffers": cap.audioBuffers])
      exit(code)
    }
  }
  cap.onError = { msg in DispatchQueue.main.async { FileHandle.standardError.write("fin-glass-capture: \(msg)\n".data(using: .utf8)!); stop(4, msg) } }
  for sig in [SIGINT, SIGTERM] {
    signal(sig, SIG_IGN)
    let src = DispatchSource.makeSignalSource(signal: sig, queue: .main)
    src.setEventHandler { stop(0, sig == SIGINT ? "SIGINT" : "SIGTERM") }
    src.resume()
    keep.append(src)
  }
  // The session or the display going away mid-run ends the capture: the rest would not be glass.
  let monitor = DispatchSource.makeTimerSource(queue: .main)
  monitor.schedule(deadline: .now() + 1, repeating: 1)
  monitor.setEventHandler {
    let s = sessionState(display: display.displayID)
    if let p = s.problem { cap.queue.async { cap.write(["type": "error", "hostNs": hostNs(), "message": p]) }; FileHandle.standardError.write("fin-glass-capture: \(p)\n".data(using: .utf8)!); stop(3, p) }
    let covers = coveringWindows(w)
    if !covers.isEmpty { cap.queue.async { cap.write(["type": "warning", "hostNs": hostNs(), "coveredBy": covers]) } }
  }
  monitor.resume()
  keep.append(monitor)

  do { for s in streams { try await s.startCapture() } } catch { fail("the capture did not start: \(error.localizedDescription)", code: 2) }
  keep.append(contentsOf: streams as [AnyObject])
  keep.append(cap)
  say(["type": "ready", "hostNs": hostNs(), "refreshHz": refresh, "window": windowDict(w)])
  if a.seconds > 0 { DispatchQueue.main.asyncAfter(deadline: .now() + a.seconds) { stop(0, "seconds") } }
}

let args = parseArgs()
switch args.command {
case "check": Task { await check(args) }
case "capture": Task { await capture(args) }
case "clock":
  say(["type": "clock", "hostNs": hostNs(), "hostClockNs": cmNs(CMClockGetTime(CMClockGetHostTimeClock())) ?? -1])
  exit(0)
default: fail("unknown command \(args.command): check, capture or clock")
}
dispatchMain()
