//! Pictures of the game: capturing them, scaling them, and Windows' built-in text recognition.
use anyhow::{Context, Result, ensure};
use windows::{
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::GetClientRect,
};

/// Pixels as blue, green, red, unused.
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[u8; 4]>,
}

pub struct Word {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Picture {
    /// Copies what is on screen where the game is. One call per key press, as the game's rules ask.
    pub fn capture(game: HWND) -> Result<Self> {
        // SAFETY: every handle is checked or released here, and the buffer fits width * height.
        unsafe {
            let mut area = RECT::default();
            let mut origin = POINT::default();
            GetClientRect(game, &mut area);
            ClientToScreen(game, &mut origin);
            let (width, height) = (area.right, area.bottom);
            ensure!(width > 0 && height > 0, "The game window is not visible");

            let screen = GetDC(std::ptr::null_mut());
            let memory = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let previous = SelectObject(memory, bitmap);
            let copied = BitBlt(memory, 0, 0, width, height, screen, origin.x, origin.y, SRCCOPY);
            SelectObject(memory, previous);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Negative: top row first.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut pixels = vec![[0u8; 4]; width as usize * height as usize];
            let rows = GetDIBits(
                memory,
                bitmap,
                0,
                height as u32,
                pixels.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            );
            DeleteObject(bitmap);
            DeleteDC(memory);
            ReleaseDC(std::ptr::null_mut(), screen);
            ensure!(copied != 0 && rows == height, "Windows did not allow reading the screen");
            Ok(Self { width: width as usize, height: height as usize, pixels })
        }
    }

    pub fn at(&self, x: usize, y: usize) -> [u8; 4] {
        self.pixels[y * self.width + x]
    }

    /// Average brightness of one pixel, 0 to 255.
    pub fn light(&self, x: usize, y: usize) -> f32 {
        let [b, g, r, _] = self.at(x, y);
        (f32::from(b) + f32::from(g) + f32::from(r)) / 3.0
    }

    /// Cuts out a rectangle (clipped to the picture) and scales it to the given size.
    pub fn cut(&self, x: f32, y: f32, w: f32, h: f32, width: usize, height: usize) -> Self {
        // For each new pixel, the two old ones it lies between and how close it is to the second.
        let between = |from: f32, size: f32, count: usize, most: usize| {
            (0..count).map(move |i| {
                let at = from + (i as f32 + 0.5) * size / count as f32 - 0.5;
                let at = at.clamp(0.0, (most - 1) as f32);
                let first = at as usize;
                (first, (first + 1).min(most - 1), at - first as f32)
            })
        };
        let columns: Vec<_> = between(x, w, width, self.width).collect();
        let mut pixels = Vec::with_capacity(width * height);
        for (y0, y1, fy) in between(y, h, height, self.height) {
            let line = |y: usize| &self.pixels[y * self.width..][..self.width];
            let (upper, lower) = (line(y0), line(y1));
            pixels.extend(columns.iter().map(|&(x0, x1, fx)| {
                let (a, b, c, d) = (upper[x0], upper[x1], lower[x0], lower[x1]);
                let mix = |a: u8, b: u8| f32::from(a) * (1.0 - fx) + f32::from(b) * fx;
                // Not `round`, a slow function call for processors in general.
                std::array::from_fn(|i| {
                    (mix(a[i], b[i]) * (1.0 - fy) + mix(c[i], d[i]) * fy + 0.5) as u8
                })
            }));
        }
        Self { width, height, pixels }
    }

    /// Reads the text in the picture. Not for the UI thread: it blocks until Windows is done.
    pub fn words(&self) -> Result<Vec<Word>> {
        let engine = OcrEngine::TryCreateFromUserProfileLanguages()
            .context("Windows has no text recognition for your language installed")?;
        let writer = DataWriter::new()?;
        writer.WriteBytes(self.pixels.as_flattened())?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
            &writer.DetachBuffer()?,
            BitmapPixelFormat::Bgra8,
            self.width as i32,
            self.height as i32,
        )?;
        let result = engine.RecognizeAsync(&bitmap)?.join()?;
        let mut words = Vec::new();
        for line in result.Lines()? {
            for word in line.Words()? {
                let area = word.BoundingRect()?;
                words.push(Word {
                    text: word.Text()?.to_string(),
                    x: area.X,
                    y: area.Y,
                    width: area.Width,
                    height: area.Height,
                });
            }
        }
        Ok(words)
    }
}
