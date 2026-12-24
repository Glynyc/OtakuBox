//! Playing one file with GStreamer. The stream is tied to one output: when that output goes
//! away, the sound ends there and never moves to another one (the speakers, say).

use std::path::Path;

use gst::glib;
use gst::prelude::*;
use gstreamer as gst;

use crate::error::{AppError, AppResult};

#[derive(Debug, PartialEq)]
pub enum Event {
    /// Loaded, at its start position.
    Ready,
    /// The real end of the audio, whatever its length was thought to be.
    Ended,
    OutputGone,
    Failed(String),
}

/// What the player needs from whatever makes the sound; the tests have a pretend one.
pub trait Sound {
    /// Loads a file, paused at `start_ms`. `output`: the one to tie the sound to.
    fn load(&mut self, path: &Path, start_ms: u64, speed: f64, output: Option<&str>);
    fn unload(&mut self);
    fn set_playing(&mut self, on: bool);
    fn seek(&mut self, ms: u64, speed: f64);
    /// 0 to 1, as an amplitude.
    fn set_gain(&mut self, gain: f64);
    fn position(&self) -> Option<u64>;
    fn duration(&self) -> Option<u64>;
    fn events(&mut self) -> Vec<Event>;
}

const SINK: &str = "otakubox-output";

/// Slow speeds need the sound in pieces of a fixed size: AVI files bring very small ones, and
/// `scaletempo` then plays far too slowly. The element for it is in gst-plugins-bad.
const SPLIT: &str = "audiobuffersplit";

pub fn can_slow_videos() -> bool {
    gst::init().is_ok() && gst::ElementFactory::find(SPLIT).is_some()
}

struct Loaded {
    pipeline: gst::Element,
    gain: gst::Element,
    bus: gst::Bus,
    /// Seek here once it's loaded.
    start: Option<(u64, f64)>,
    ready: bool,
    playing: bool,
    missing: Option<String>,
}

#[derive(Default)]
pub struct GstSound {
    now: Option<Loaded>,
    gain: f64,
    failed: Option<String>,
    /// The tests play into nothing.
    pub silent: bool,
}

fn error(e: impl std::fmt::Display) -> AppError {
    AppError::msg(format!("Can't play audio: {e}"))
}

fn go(p: &gst::Element, ms: u64, speed: f64) {
    let flags = gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE;
    let _ = p.seek(speed, flags, gst::SeekType::Set, gst::ClockTime::from_mseconds(ms), gst::SeekType::None, gst::ClockTime::NONE);
}

impl GstSound {
    fn build(&self, path: &Path, output: Option<&str>) -> AppResult<Loaded> {
        gst::init().map_err(error)?;
        let split = if can_slow_videos() { format!("{SPLIT} output-buffer-duration=1/10 !") } else { String::new() };
        let filter = gst::parse_bin_from_description(
            &format!("audioconvert name=first ! audioresample ! {split} scaletempo ! audioconvert ! volume name=gain"),
            true,
        )
        .map_err(error)?;
        // The output would name its stream after the track, and KDE's volume mixer shows that.
        if let Some(pad) = filter.by_name("first").and_then(|e| e.static_pad("sink")) {
            pad.add_probe(gst::PadProbeType::EVENT_DOWNSTREAM, |_, info| match &info.data {
                Some(gst::PadProbeData::Event(e)) if e.type_() == gst::EventType::Tag => gst::PadProbeReturn::Drop,
                _ => gst::PadProbeReturn::Ok,
            });
        }
        let sink = if self.silent {
            gst::ElementFactory::make("fakesink").name(SINK).property("sync", true).build()
        } else {
            let mut props = gst::Structure::builder("props").field("application.name", "OtakuBox").field("media.name", "OtakuBox");
            if output.is_some() {
                props = props.field("node.dont-reconnect", "true").field("node.dont-fallback", "true");
            }
            gst::ElementFactory::make("pulsesink")
                .name(SINK)
                .property("client-name", "OtakuBox")
                .property("device", output)
                .property("stream-properties", props.build())
                .build()
        }
        .map_err(error)?;
        let gain = filter.by_name("gain").ok_or_else(|| error("no volume control"))?;
        gain.set_property("volume", self.gain);
        let pipeline = gst::ElementFactory::make("playbin3").build().map_err(error)?;
        pipeline.set_property("uri", glib::filename_to_uri(path, None).map_err(error)?.as_str());
        pipeline.set_property_from_str("flags", "audio");
        pipeline.set_property("audio-filter", &filter);
        pipeline.set_property("audio-sink", &sink);
        let bus = pipeline.bus().ok_or_else(|| error("no message bus"))?;
        Ok(Loaded { pipeline, gain, bus, start: None, ready: false, playing: false, missing: None })
    }
}

impl Sound for GstSound {
    fn load(&mut self, path: &Path, start_ms: u64, speed: f64, output: Option<&str>) {
        self.unload();
        match self.build(path, output) {
            Ok(mut l) => {
                l.start = (start_ms > 0 || speed != 1.0).then_some((start_ms, speed));
                // A failure also arrives as a message, with the reason.
                let _ = l.pipeline.set_state(gst::State::Paused);
                self.now = Some(l);
            }
            Err(e) => self.failed = Some(e.to_string()),
        }
    }

    fn unload(&mut self) {
        self.failed = None;
        if let Some(l) = self.now.take() {
            let _ = l.pipeline.set_state(gst::State::Null);
        }
    }

    fn set_playing(&mut self, on: bool) {
        if let Some(l) = &mut self.now {
            l.playing = on;
            if l.ready {
                let _ = l.pipeline.set_state(if on { gst::State::Playing } else { gst::State::Paused });
            }
        }
    }

    fn seek(&mut self, ms: u64, speed: f64) {
        if let Some(l) = &mut self.now {
            if l.ready {
                go(&l.pipeline, ms, speed);
            } else {
                l.start = Some((ms, speed));
            }
        }
    }

    fn set_gain(&mut self, gain: f64) {
        if self.gain != gain {
            self.gain = gain;
            if let Some(l) = &self.now {
                l.gain.set_property("volume", gain);
            }
        }
    }

    fn position(&self) -> Option<u64> {
        let l = self.now.as_ref().filter(|l| l.ready)?;
        l.pipeline.query_position::<gst::ClockTime>().map(|t| t.mseconds())
    }

    fn duration(&self) -> Option<u64> {
        let l = self.now.as_ref()?;
        l.pipeline.query_duration::<gst::ClockTime>().map(|t| t.mseconds()).filter(|ms| *ms > 0)
    }

    fn events(&mut self) -> Vec<Event> {
        let mut out: Vec<Event> = self.failed.take().map(Event::Failed).into_iter().collect();
        let Some(l) = &mut self.now else { return out };
        while let Some(m) = l.bus.pop() {
            match m.view() {
                gst::MessageView::AsyncDone(_) if !l.ready => match l.start.take() {
                    Some((ms, speed)) => go(&l.pipeline, ms, speed), // done again after this
                    None => {
                        l.ready = true;
                        if l.playing {
                            let _ = l.pipeline.set_state(gst::State::Playing);
                        }
                        out.push(Event::Ready);
                    }
                },
                gst::MessageView::Eos(_) => out.push(Event::Ended),
                gst::MessageView::Element(e) => {
                    if let Some(s) = e.structure().filter(|s| s.name() == "missing-plugin") {
                        l.missing = s.get::<String>("name").ok();
                    }
                }
                gst::MessageView::Error(e) => {
                    let from_output = e.src().is_some_and(|s| s.name() == SINK);
                    out.push(if from_output && l.ready {
                        Event::OutputGone
                    } else if from_output {
                        Event::Failed("Can't open the audio output. Is one connected?".into())
                    } else if let Some(what) = &l.missing {
                        Event::Failed(format!("This file needs a decoder that isn't installed: {what}."))
                    } else {
                        eprintln!("[otakubox] playback: {} ({:?})", e.error(), e.debug());
                        Event::Failed(format!("Can't play this file: {}", e.error()))
                    });
                    break; // what follows is only more of the same
                }
                _ => {}
            }
        }
        out
    }
}

impl Drop for GstSound {
    fn drop(&mut self) {
        self.unload();
    }
}
