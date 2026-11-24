//! The round-trip examples (`every_composable_command_round_trips`): line args and the shell
//! words meaning the same, against `lines_round_trip_tests.rs`'s snapshot (ids from its setup).

use serde_json::{Value, json};

/// One example per composable command: its line args and the shell words meaning the same.
pub(super) fn examples(words: &str, srt: &str) -> Vec<(&'static str, Value, Vec<String>)> {
    let ex = |cmd: &'static str, args: Value, shell: &str| {
        (
            cmd,
            args,
            shell.split('|').map(str::to_string).collect::<Vec<_>>(),
        )
    };
    vec![
        ex(
            "asset.add",
            json!({ "path": "/m/new.mp4" }),
            "asset|add|/m/new.mp4",
        ),
        ex(
            "asset.update",
            json!({ "asset": "a5", "path": "/m/a5-v2.mp4" }),
            "asset|update|a5|/m/a5-v2.mp4",
        ),
        ex(
            "clip.insert",
            json!({ "track": "t1", "at": "after:c2", "asset": "a1", "in": "1s", "dur": "2s",
                                  "mode": "overwrite", "audioTrack": "t4" }),
            "clip|insert|--track|t1|--at|after:c2|--asset|a1|--in|1s|--dur|2s|--mode|overwrite|--audio-track|t4",
        ),
        ex(
            "clip.trim",
            json!({ "clip": "c1", "end": "-1s", "mode": "roll" }),
            "clip|trim|c1|--end|-1s|--mode|roll",
        ),
        ex(
            "clip.delete",
            json!({ "clip": "c2", "mode": "lift" }),
            "clip|delete|c2|--mode|lift",
        ),
        ex(
            "image.insert",
            json!({ "track": "t6", "at": "end", "asset": "a3", "dur": "2s" }),
            "image|insert|--track|t6|--at|end|--asset|a3|--dur|2s",
        ),
        ex(
            "graphic.insert",
            json!({ "track": "t6", "at": "end", "template": "a4", "slots": ["title=Hi"] }),
            "graphic|insert|--track|t6|--at|end|--template|a4|--slot|title=Hi",
        ),
        ex(
            "item.insert",
            json!({ "track": "t1", "at": "end", "nested": "tl2", "dur": "2s" }),
            "item|insert|--track|t1|--at|end|--nested|tl2|--dur|2s",
        ),
        ex(
            "item.move",
            json!({ "item": "g1", "to": "end" }),
            "item|move|g1|--to|end",
        ),
        ex(
            "item.split",
            json!({ "item": "c1", "at": "2s" }),
            "item|split|c1|--at|2s",
        ),
        ex(
            "item.delete",
            json!({ "item": "img1", "mode": "lift" }),
            "item|delete|img1|--mode|lift",
        ),
        ex(
            "item.trim",
            json!({ "item": "g1", "end": "-1s" }),
            "item|trim|g1|--end|-1s",
        ),
        ex(
            "item.slip",
            json!({ "item": "c2", "delta": "+2s" }),
            "item|slip|c2|+2s",
        ),
        ex(
            "item.slide",
            json!({ "item": "g1", "delta": "-1s" }),
            "item|slide|g1|-1s",
        ),
        ex(
            "item.link",
            json!({ "items": ["img1", "g1"] }),
            "item|link|img1|g1",
        ),
        ex("item.unlink", json!({ "target": "lk1" }), "item|unlink|lk1"),
        ex(
            "transition.set",
            json!({ "between": ["c1", "c2"], "dur": "1s", "curve": "equalPower", "noLinked": true }),
            "transition|set|--between|c1|c2|--dur|1s|--curve|equalPower|--no-linked",
        ),
        ex(
            "transition.remove",
            json!({ "transition": "tr1" }),
            "transition|remove|tr1",
        ),
        ex(
            "track.add",
            json!({ "kind": "audio", "index": 1, "name": "Music" }),
            "track|add|--kind|audio|--index|1|--name|Music",
        ),
        ex("track.remove", json!({ "track": "t4" }), "track|remove|t4"),
        ex(
            "track.move",
            json!({ "track": "t4", "index": 0 }),
            "track|move|t4|--index|0",
        ),
        ex(
            "track.set",
            json!({ "target": "t1", "path": "mute", "value": true }),
            "track|set|t1|mute|true",
        ),
        ex(
            "timeline.add",
            json!({ "name": "Cut 2", "rate": "25", "resolution": "1280x720" }),
            "timeline|add|--name|Cut 2|--rate|25|--resolution|1280x720",
        ),
        ex(
            "timeline.set",
            json!({ "target": "tl2", "path": "name", "value": "Alt 2" }),
            "timeline|set|tl2|name|Alt 2",
        ),
        ex(
            "timeline.remove",
            json!({ "timeline": "tl2" }),
            "timeline|remove|tl2",
        ),
        ex(
            "marker.add",
            json!({ "at": "3s", "label": "beat", "color": "#ff0000" }),
            "marker|add|--at|3s|--label|beat|--color|#ff0000",
        ),
        ex(
            "marker.set",
            json!({ "target": "m1", "path": "label", "value": "drop 2" }),
            "marker|set|m1|label|drop 2",
        ),
        ex(
            "marker.remove",
            json!({ "marker": "m1" }),
            "marker|remove|m1",
        ),
        ex(
            "bin.add",
            json!({ "name": "Music", "parent": "b1" }),
            "bin|add|--name|Music|--parent|b1",
        ),
        ex("bin.move", json!({ "bin": "b2" }), "bin|move|b2"),
        ex("bin.remove", json!({ "bin": "b2" }), "bin|remove|b2"),
        ex(
            "asset.move",
            json!({ "asset": "a5", "bin": "b1" }),
            "asset|move|a5|--bin|b1",
        ),
        ex("asset.remove", json!({ "asset": "a5" }), "asset|remove|a5"),
        ex(
            "param.set",
            json!({ "target": "c2", "path": "opacity", "value": 0.5 }),
            "param|set|c2|opacity|0.5",
        ),
        ex(
            "keyframe.set",
            json!({ "item": "c1", "path": "opacity", "at": "1s", "value": "0.25", "interp": "easeIn" }),
            "keyframe|set|c1|opacity|--at|1s|0.25|--interp|easeIn",
        ),
        ex(
            "keyframe.remove",
            json!({ "item": "c1", "path": "opacity", "at": "0" }),
            "keyframe|remove|c1|opacity|--at|0",
        ),
        ex(
            "effect.add",
            json!({ "item": "c2", "kind": "blur", "index": 0 }),
            "effect|add|c2|blur|--index|0",
        ),
        ex(
            "effect.remove",
            json!({ "item": "c1", "effect": "fx1" }),
            "effect|remove|c1|fx1",
        ),
        ex(
            "effect.move",
            json!({ "item": "c1", "effect": "fx1", "index": 0 }),
            "effect|move|c1|fx1|--index|0",
        ),
        ex(
            "mask.set",
            json!({ "item": "c1", "matte": "a2", "feather": 2.5, "invert": true }),
            "mask|set|c1|--matte|a2|--feather|2.5|--invert",
        ),
        ex("mask.remove", json!({ "item": "c1" }), "mask|remove|c1"),
        ex(
            "caption.import",
            json!({ "track": "t7", "words": words, "style": "preset:bold", "at": "20s" }),
            &format!("caption|import|--track|t7|--words|{words}|--style|preset:bold|--at|20s"),
        ),
        ex(
            "caption.set-text",
            json!({ "item": "cap1", "text": "w:3..w:9 stays" }),
            "caption|set-text|cap1|w:3..w:9 stays",
        ),
        ex(
            "caption.split",
            json!({ "item": "cap1", "word": 1 }),
            "caption|split|cap1|--word|1",
        ),
        ex(
            "caption.merge",
            json!({ "item": "cap1", "with": "cap2" }),
            "caption|merge|cap1|cap2",
        ),
        ex(
            "caption.style",
            json!({ "item": "cap1", "style": "preset:bold", "clear": true }),
            "caption|style|cap1|preset:bold|--clear",
        ),
        ex(
            "style.add",
            json!({ "name": "Small", "from": "preset:bold" }),
            "style|add|--name|Small|--from|preset:bold",
        ),
        ex(
            "style.set",
            json!({ "target": "st1", "path": "name", "value": "Huge" }),
            "style|set|st1|name|Huge",
        ),
        ex(
            "style.remove",
            json!({ "style": "st1" }),
            "style|remove|st1",
        ),
        ex(
            "fonts.pin",
            json!({ "family": "Inter", "weight": 700, "italic": true }),
            "fonts|pin|Inter|--weight|700|--italic",
        ),
        ex(
            "fonts.repin",
            json!({ "key": "inter-700" }),
            "fonts|repin|inter-700",
        ),
        ex(
            "fonts.unpin",
            json!({ "key": "inter-700" }),
            "fonts|unpin|inter-700",
        ),
        // More rows, so that every argument of every composable command is given once.
        ex(
            "asset.add",
            json!({ "path": "/m/matte.mp4", "matte": true }),
            "asset|add|/m/matte.mp4|--matte",
        ),
        ex(
            "clip.insert",
            json!({ "track": "t1", "at": "end", "asset": "a1", "out": "3s", "noAudio": true }),
            "clip|insert|--track|t1|--at|end|--asset|a1|--out|3s|--no-audio",
        ),
        ex(
            "clip.trim",
            json!({ "clip": "c2", "start": "+0.5s" }),
            "clip|trim|c2|--start|+0.5s",
        ),
        ex(
            "image.insert",
            json!({ "track": "t6", "at": "1s", "asset": "a3", "dur": "1s", "mode": "ripple" }),
            "image|insert|--track|t6|--at|1s|--asset|a3|--dur|1s|--mode|ripple",
        ),
        ex(
            "graphic.insert",
            json!({ "track": "t6", "at": "end", "template": "a4", "dur": "2s", "mode": "ripple",
                                     "slots": ["title=Hi", "tint=#ff0000"] }),
            "graphic|insert|--track|t6|--at|end|--template|a4|--dur|2s|--mode|ripple|--slot|title=Hi|--slot|tint=#ff0000",
        ),
        ex(
            "item.insert",
            json!({ "track": "t1", "at": "1s", "nested": "tl2", "sourceIn": "1s", "dur": "1s", "mode": "ripple" }),
            "item|insert|--track|t1|--at|1s|--nested|tl2|--source-in|1s|--dur|1s|--mode|ripple",
        ),
        ex(
            "item.move",
            json!({ "item": "c5", "to": "3s", "track": "t3", "mode": "overwrite" }),
            "item|move|c5|--to|3s|--track|t3|--mode|overwrite",
        ),
        ex(
            "item.trim",
            json!({ "item": "c2", "start": "+1s", "mode": "overwrite" }),
            "item|trim|c2|--start|+1s|--mode|overwrite",
        ),
        ex(
            "transition.set",
            json!({ "between": ["c1", "c2"], "dur": "1s", "kind": "dissolve" }),
            "transition|set|--between|c1|c2|--dur|1s|--kind|dissolve",
        ),
        // A pack kind with parameters (arch D47): planned alike; the commit refuses it until 8H.
        ex(
            "transition.set",
            json!({ "between": ["c1", "c2"], "dur": "1s", "kind": "@acme/fx:wipe",
                    "set": ["angle=45"] }),
            "transition|set|--between|c1|c2|--dur|1s|--kind|@acme/fx:wipe|--set|angle=45",
        ),
        ex(
            "track.remove",
            json!({ "track": "t6", "withItems": true }),
            "track|remove|t6|--with-items",
        ),
        ex(
            "track.set",
            json!({ "target": "t1", "path": "mute", "reset": true }),
            "track|set|t1|mute|--reset",
        ),
        ex(
            "timeline.set",
            json!({ "target": "tl2", "path": "name", "reset": true }),
            "timeline|set|tl2|name|--reset",
        ),
        ex(
            "marker.add",
            json!({ "at": "4s", "label": "end", "dur": "1s", "timeline": "tl2" }),
            "--timeline|tl2|marker|add|--at|4s|--label|end|--dur|1s",
        ),
        ex(
            "marker.set",
            json!({ "target": "m1", "path": "color", "reset": true }),
            "marker|set|m1|color|--reset",
        ),
        ex(
            "track.add",
            json!({ "kind": "video", "timeline": "tl2" }),
            "track|add|--kind|video|--timeline|tl2",
        ),
        ex(
            "param.set",
            json!({ "target": "c2", "path": "opacity", "reset": true }),
            "param|set|c2|opacity|--reset",
        ),
        ex(
            "keyframe.set",
            json!({ "item": "c1", "path": "opacity", "key": "kf1", "at": "2s", "value": "0.3" }),
            "keyframe|set|c1|opacity|--key|kf1|--at|2s|0.3",
        ),
        ex(
            "keyframe.remove",
            json!({ "item": "c1", "path": "opacity", "key": "kf1" }),
            "keyframe|remove|c1|opacity|--key|kf1",
        ),
        ex(
            "effect.add",
            json!({ "item": "c2", "kind": "blur", "set": ["radius=4", "enabled=true"] }),
            "effect|add|c2|blur|--set|radius=4|--set|enabled=true",
        ),
        ex(
            "mask.set",
            json!({ "item": "c2", "matte": "a2", "choke": 1 }),
            "mask|set|c2|--matte|a2|--choke|1",
        ),
        ex(
            "caption.import",
            json!({ "track": "t7", "srt": srt, "style": "preset:bold" }),
            &format!("caption|import|--track|t7|--srt|{srt}|--style|preset:bold"),
        ),
        ex(
            "caption.style",
            json!({ "item": "cap1", "style": "preset:bold", "set": ["text.size=40", "text.italic=true"] }),
            "caption|style|cap1|preset:bold|--set|text.size=40|--set|text.italic=true",
        ),
        ex(
            "style.add",
            json!({ "name": "Tall", "set": ["text.size=48"] }),
            "style|add|--name|Tall|--set|text.size=48",
        ),
        ex(
            "style.set",
            json!({ "target": "st1", "path": "text.size", "reset": true }),
            "style|set|st1|text.size|--reset",
        ),
        ex(
            "bin.move",
            json!({ "bin": "b1", "parent": "b2" }),
            "bin|move|b1|--parent|b2",
        ),
        ex(
            "fonts.pin",
            json!({ "asset": "a3", "fallback": 1 }),
            "fonts|pin|--asset|a3|--fallback|1",
        ),
        ex(
            "fonts.repin",
            json!({ "key": "inter-700", "catalogVersion": "2026.1" }),
            "fonts|repin|inter-700|--catalog-version|2026.1",
        ),
    ]
}
