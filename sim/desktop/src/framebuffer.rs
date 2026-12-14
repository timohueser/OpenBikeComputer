//! A plain in-memory `DrawTarget`: a packed RGB888 pixel buffer the host owns.
//!
//! The shared [`obc_render::RenderScratch`] runs the firmware-identical rendering code but draws
//! into this buffer, and the host then uploads it to a GPU texture or encodes it to a PNG. The
//! firmware draws into its real panel driver instead, so only this target differs.

use embedded_graphics::{pixelcolor::Rgb888, prelude::*, primitives::Rectangle};

/// An owned RGB888 framebuffer, three bytes a pixel, row-major.
pub struct Framebuffer {
    width: u32,
    height: u32,
    buf: Vec<u8>,
}

impl Framebuffer {
    pub fn new(width: u32, height: u32) -> Self {
        Framebuffer { width, height, buf: vec![0u8; (width * height * 3) as usize] }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// The raw packed RGB888 bytes, `width * height * 3` long.
    pub fn as_rgb888(&self) -> &[u8] {
        &self.buf
    }

    /// Write one pixel, clipping to the buffer bounds: the renderer projects geometry that can
    /// land off-screen.
    #[inline]
    fn put(&mut self, x: i32, y: i32, c: Rgb888) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let i = ((y as u32 * self.width + x as u32) * 3) as usize;
        self.buf[i] = c.r();
        self.buf[i + 1] = c.g();
        self.buf[i + 2] = c.b();
    }
}

impl OriginDimensions for Framebuffer {
    fn size(&self) -> Size {
        Size::new(self.width, self.height)
    }
}

impl DrawTarget for Framebuffer {
    type Color = Rgb888;
    // The buffer cannot fail to accept a pixel, and out-of-bounds writes are clipped.
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(p, c) in pixels {
            self.put(p.x, p.y, c);
        }
        Ok(())
    }

    /// Fast path for the renderer's rectangle fills.
    fn fill_solid(&mut self, area: &Rectangle, color: Self::Color) -> Result<(), Self::Error> {
        let clipped = area.intersection(&self.bounding_box());
        if let Some(br) = clipped.bottom_right() {
            for y in clipped.top_left.y..=br.y {
                for x in clipped.top_left.x..=br.x {
                    self.put(x, y, color);
                }
            }
        }
        Ok(())
    }

    fn clear(&mut self, color: Self::Color) -> Result<(), Self::Error> {
        for px in self.buf.as_chunks_mut::<3>().0 {
            px[0] = color.r();
            px[1] = color.g();
            px[2] = color.b();
        }
        Ok(())
    }
}
