//! Small pictures for the reader's page grid. They stay in memory. READ-ONLY.

use std::collections::VecDeque;
use std::io::Cursor;
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use image::codecs::jpeg::JpegEncoder;
use image::{ImageDecoder, ImageReader, Limits};

const SIDE: u32 = 320;
const KEEP: usize = 32 << 20;
/// Large pages take over 100 MB each while they're made.
const AT_ONCE: usize = 3;

/// Install, revision, version and page.
pub type Id = (i64, u64, usize, usize);

#[derive(Default)]
pub struct Thumbs {
    /// Newest last.
    made: Mutex<VecDeque<(Id, Arc<Vec<u8>>)>>,
    busy: Mutex<usize>,
    free: Condvar,
}

fn small(page: &[u8]) -> Option<Vec<u8>> {
    let mut r = ImageReader::new(Cursor::new(page)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(1 << 30);
    r.limits(limits);
    let mut d = r.into_decoder().ok()?;
    let turn = d.orientation().ok();
    let mut img = image::DynamicImage::from_decoder(d).ok()?.thumbnail(SIDE, SIDE);
    if let Some(turn) = turn {
        img.apply_orientation(turn);
    }
    let mut out = vec![];
    JpegEncoder::new_with_quality(&mut out, 80).encode_image(&img.to_rgb8()).ok()?;
    Some(out)
}

impl Thumbs {
    fn kept(&self, id: Id) -> Option<Vec<u8>> {
        let made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        made.iter().find(|(i, _)| *i == id).map(|(_, b)| b.to_vec())
    }

    /// Waits its turn, so only a few pages are decoded at once.
    pub fn get(&self, id: Id, page: impl FnOnce() -> Option<Vec<u8>>) -> Option<Vec<u8>> {
        if let Some(b) = self.kept(id) {
            return Some(b);
        }
        let busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        *self.free.wait_while(busy, |n| *n >= AT_ONCE).unwrap_or_else(PoisonError::into_inner) += 1;
        // A broken picture may not take the place with it.
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.kept(id).or_else(|| small(&page()?)))).ok().flatten();
        *self.busy.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        self.free.notify_one();
        let bytes = made?;
        let mut kept = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        if !kept.iter().any(|(i, _)| *i == id) {
            kept.push_back((id, Arc::new(bytes.clone())));
        }
        while kept.iter().map(|(_, b)| b.len()).sum::<usize>() > KEEP {
            kept.pop_front();
        }
        Some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::super::pages::tests::png;
    use super::*;

    #[test]
    fn thumbnails_are_small_and_kept() {
        let t = Thumbs::default();
        let b = t.get((1, 1, 0, 0), || Some(png(1000, 2000))).unwrap();
        let i = image::load_from_memory(&b).unwrap();
        assert_eq!((i.width(), i.height()), (160, 320));
        assert_eq!(t.get((1, 1, 0, 0), || panic!("made again")), Some(b));
        assert_eq!(t.get((1, 1, 0, 1), || Some(b"broken".to_vec())), None);
        for n in 2..6 {
            assert_eq!(t.get((1, 1, 0, n), || panic!("on purpose")), None);
        }
        assert!(t.get((1, 1, 0, 9), || Some(png(5, 5))).is_some(), "still works");
    }
}
