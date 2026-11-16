//! A streaming call (plan 6E Decision 21): `Chunk` frames handed to a callback one value at a
//! time and acknowledged after each frame, until the server's `Exit`, the callback's
//! [`Flow::Stop`], or `go_on` answering `false` while fin waits (Ctrl-C). A child module of
//! `client`, so it reads the connection itself; [`Client::call`] stays unary.
//!
//! A stream may be quiet for as long as the thing it watches (a queued export: hours), so it
//! reads without a timeout, asking `go_on` every [`TICK`]. Stopping leaves the stream open on
//! the server and a read outstanding here: the connection is then done, and dropping it ends
//! the stream (`jobs.watch` releases its watcher when its connection closes).

use std::time::Duration;

use fin_core::CoreError;
use serde_json::{Value, json};

use super::{Client, Frame, parse_frame, request_frame};
use crate::output::unavailable;

/// How often a waiting stream asks `go_on`.
pub const TICK: Duration = Duration::from_millis(100);

/// [`TICK`], or `FIN_TEST_STREAM_TICK_MS` (test hooks: a test that needs the stream's end, not
/// the tick, to be the first thing fin sees after a Ctrl-C).
fn tick() -> Duration {
    crate::backend::test_hook("FIN_TEST_STREAM_TICK_MS")
        .and_then(|v| v.to_str()?.parse::<u64>().ok())
        .map_or(TICK, Duration::from_millis)
}

/// What the item callback wants next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Continue,
    Stop,
}

/// How a stream ended.
#[derive(Debug)]
pub enum StreamEnd {
    /// The callback answered [`Flow::Stop`].
    Stopped,
    /// `go_on` answered `false` while fin waited.
    Interrupted,
    /// The server ended it: its value, or its error (`WATCH_LAGGING`, `CANCELLED`, …).
    Ended(Result<Value, CoreError>),
}

impl Client {
    /// Sends `tag` and follows its stream. Outer error: fin's own (transport, a closed
    /// connection); the server's answer is in [`StreamEnd::Ended`]. Use a connection made for
    /// it: after [`StreamEnd::Stopped`] or [`StreamEnd::Interrupted`] it is spent.
    pub fn stream(
        &mut self,
        tag: &str,
        payload: Value,
        mut on_item: impl FnMut(Value) -> Flow,
        mut go_on: impl FnMut() -> bool,
    ) -> Result<StreamEnd, CoreError> {
        let id = self.next_id.to_string();
        self.next_id += 1;
        self.send(&request_frame(&id, tag, &payload, &self.headers))?;
        loop {
            if !go_on() {
                return Ok(StreamEnd::Interrupted);
            }
            let line = match self.conn.poll_line(tick(), &mut go_on) {
                Ok(Some(line)) => line,
                Ok(None) => return Ok(StreamEnd::Interrupted),
                Err(e) => return Err(self.io_error("stream", &e)),
            };
            if line.is_empty() || !line.ends_with('\n') {
                let reason = if line.is_empty() {
                    "the server closed the connection"
                } else {
                    "the server closed the connection mid-frame"
                };
                return Err(unavailable(
                    json!({ "endpoint": self.endpoint.display(), "reason": reason }),
                ));
            }
            if line.trim().is_empty() {
                continue;
            }
            let frame = match parse_frame(line.trim_end()) {
                Ok(frame) => frame,
                Err(e) => return Ok(StreamEnd::Ended(Err(e))),
            };
            match frame {
                Frame::Exit { request_id, result } if request_id == id => {
                    return Ok(StreamEnd::Ended(result));
                }
                Frame::Chunk { request_id, values } if request_id == id => {
                    for v in values {
                        if on_item(v) == Flow::Stop {
                            return Ok(StreamEnd::Stopped);
                        }
                    }
                    self.send(&json!({ "_tag": "Ack", "requestId": id }))?;
                }
                Frame::Defect(defect) => {
                    return Ok(StreamEnd::Ended(Err(CoreError::new(
                        "INTERNAL",
                        "the server reported a protocol defect",
                    )
                    .with_details(json!({ "defect": defect, "tag": tag }))
                    .with_fix("report this as a bug in finisherd"))));
                }
                Frame::Exit { .. } | Frame::Chunk { .. } | Frame::Pong => {}
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    use super::*;
    use crate::endpoint::Endpoint;

    /// A server that answers the first request with `frames` (`{id}` replaced by its id) and
    /// records every line it reads after it.
    fn serve(
        frames: Vec<String>,
    ) -> (
        tempfile::TempDir,
        Endpoint,
        std::sync::mpsc::Receiver<String>,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (conn, _) = listener.accept().unwrap();
            let mut io = BufReader::new(conn);
            let mut line = String::new();
            io.read_line(&mut line).unwrap();
            let req: Value = serde_json::from_str(&line).unwrap();
            let id = req["id"].as_str().unwrap().to_string();
            for f in frames {
                let f = f.replace("{id}", &id);
                io.get_mut().write_all(format!("{f}\n").as_bytes()).unwrap();
            }
            loop {
                line.clear();
                if io.read_line(&mut line).unwrap_or(0) == 0 {
                    return;
                }
                let _ = tx.send(line.trim_end().to_string());
            }
        });
        (dir, Endpoint::Socket(path), rx)
    }

    fn open(ep: &Endpoint) -> Client {
        Client::open(ep, Duration::from_secs(5), None).unwrap()
    }

    #[test]
    fn chunks_reach_the_callback_and_are_acknowledged_until_the_exit() {
        let (_dir, ep, seen) = serve(vec![
            r#"{"_tag":"Chunk","requestId":"{id}","values":[1,2]}"#.into(),
            r#"{"_tag":"Chunk","requestId":"other","values":[9]}"#.into(),
            r#"{"_tag":"Chunk","requestId":"{id}","values":[3]}"#.into(),
            r#"{"_tag":"Exit","requestId":"{id}","exit":{"_tag":"Failure","cause":[{"_tag":"Fail","error":{"code":"WATCH_LAGGING","message":"m","details":{}}}]}}"#.into(),
        ]);
        let mut got = Vec::new();
        let end = open(&ep)
            .stream(
                "jobs.watch",
                json!({}),
                |v| {
                    got.push(v);
                    Flow::Continue
                },
                || true,
            )
            .unwrap();
        assert_eq!(got, [json!(1), json!(2), json!(3)]);
        match end {
            StreamEnd::Ended(Err(e)) => assert_eq!(e.code, "WATCH_LAGGING"),
            other => panic!("{other:?}"),
        }
        let acks: Vec<String> = seen.iter().take(2).collect();
        assert!(acks.iter().all(|a| a.contains("\"Ack\"")), "{acks:?}");
    }

    #[test]
    fn the_callback_and_go_on_stop_the_stream() {
        let (_dir, ep, _) = serve(vec![
            r#"{"_tag":"Chunk","requestId":"{id}","values":[1,2]}"#.into(),
        ]);
        let end = open(&ep)
            .stream("jobs.watch", json!({}), |_| Flow::Stop, || true)
            .unwrap();
        assert!(matches!(end, StreamEnd::Stopped), "{end:?}");

        // A quiet stream: go_on is asked while fin waits.
        let (_dir, ep, _) = serve(vec![]);
        let mut asked = 0;
        let end = open(&ep)
            .stream(
                "jobs.watch",
                json!({}),
                |_| Flow::Continue,
                || {
                    asked += 1;
                    asked < 4
                },
            )
            .unwrap();
        assert!(matches!(end, StreamEnd::Interrupted), "{end:?}");
        assert_eq!(asked, 4);
    }
}
