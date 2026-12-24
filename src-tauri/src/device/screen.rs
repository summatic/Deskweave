//! The device's screen as a row of pictures. The page asks for the next one when it has drawn the
//! last, so a slow page skips pictures instead of falling behind. Nobody asking ends the stream.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::{sleep_until, timeout, Instant};

use super::control::{Control, Image, ImageFormat};

const RGBA: i32 = 1;
/// The longest that a page waits for a change. Then it asks again.
const MOST_WAIT: Duration = Duration::from_secs(10);
/// How long pictures go on without a page that asks.
const UNWATCHED: Duration = Duration::from_secs(15);
const BETWEEN: Duration = Duration::from_millis(33);

#[derive(Default)]
struct Picture {
    /// Which stream it is from. Another size starts another stream.
    stream: u32,
    /// Counts over all streams.
    number: u32,
    /// Number, width and height, then four bytes for each pixel.
    bytes: Vec<u8>,
}

struct Stream {
    id: u32,
    size: (u32, u32),
    asked: Instant,
}

pub struct Screen {
    last: watch::Sender<Arc<Picture>>,
    stream: Mutex<Option<Stream>>,
    count: AtomicU32,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            last: watch::Sender::default(),
            stream: Mutex::default(),
            count: AtomicU32::new(0),
        }
    }
}

impl Screen {
    /// Waits for a picture other than number `after` that fits into `size`. Empty if nothing changed
    /// for a while.
    pub async fn next(
        self: &Arc<Self>,
        control: &Control,
        after: u32,
        size: (u32, u32),
    ) -> Vec<u8> {
        let id = self.stream(control, size);
        let mut last = self.last.subscribe();
        let found = last.wait_for(|picture| picture.stream == id && picture.number != after);
        let bytes = match timeout(MOST_WAIT, found).await {
            Ok(Ok(picture)) => picture.bytes.clone(),
            _ => Vec::new(),
        };
        bytes
    }

    /// The stream of this size, started if there is none.
    fn stream(self: &Arc<Self>, control: &Control, size: (u32, u32)) -> u32 {
        let mut stream = self.stream.lock().unwrap();
        if let Some(running) = stream.as_mut().filter(|it| it.size == size) {
            running.asked = Instant::now();
            return running.id;
        }
        let id = self.count.fetch_add(1, Ordering::Relaxed) + 1;
        *stream = Some(Stream {
            id,
            size,
            asked: Instant::now(),
        });
        let (screen, control) = (self.clone(), control.clone());
        tauri::async_runtime::spawn(async move {
            screen.follow(&control, id, size).await;
            let mut stream = screen.stream.lock().unwrap();
            stream.take_if(|it| it.id == id);
        });
        id
    }

    fn is_watched(&self, id: u32) -> bool {
        let stream = self.stream.lock().unwrap();
        let running = stream.as_ref().filter(|it| it.id == id);
        running.is_some_and(|it| it.asked.elapsed() < UNWATCHED)
    }

    async fn follow(&self, control: &Control, id: u32, (width, height): (u32, u32)) {
        let format = ImageFormat {
            format: RGBA,
            width,
            height,
        };
        let Ok(mut pictures) = control.pictures(format).await else {
            return;
        };
        while self.is_watched(id) {
            let next = Instant::now() + BETWEEN;
            match timeout(Duration::from_secs(1), pictures.message()).await {
                Ok(Ok(Some(image))) => self.show(id, image),
                // A still screen sends nothing.
                Err(_) => continue,
                Ok(_) => return,
            }
            sleep_until(next).await;
        }
    }

    fn show(&self, id: u32, image: Image) {
        let format = image.format.unwrap_or_default();
        let (width, height) = (format.width, format.height);
        // The screen is off, or this is another format.
        if width == 0 || image.image.len() != width as usize * height as usize * 4 {
            return;
        }
        let number = self.count.fetch_add(1, Ordering::Relaxed) + 1;
        let mut bytes = Vec::with_capacity(12 + image.image.len());
        for value in [number, width, height] {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend(image.image);
        self.last.send_replace(Arc::new(Picture {
            stream: id,
            number,
            bytes,
        }));
    }
}
