use crate::fine::Point;
use crate::gl::*;
use crate::laid::colour;
use session::Picture;
use std::ffi::c_void;

const SAMPLES: i32 = 8;
const FACE_CORNERS: &str = "#version 330\nlayout(location=0) in vec2 at; layout(location=1) in vec4 colour; uniform vec2 size; flat out vec4 paint;\nvoid main() { paint = colour; gl_Position = vec4(at.x * 2.0 / size.x - 1.0, 1.0 - at.y * 2.0 / size.y, 0.0, 1.0); }\n";
const INNER_CORNERS: &str = "#version 330\nlayout(location=0) in vec2 at; layout(location=1) in vec4 ink; uniform vec2 size; uniform sampler2D inks; flat out vec4 paint;\nvoid main() { paint = texelFetch(inks, ivec2(int(ink.r * 255.0 + 0.5), 0), 0); gl_Position = vec4(at.x * 2.0 / size.x - 1.0, 1.0 - at.y * 2.0 / size.y, 0.0, 1.0); }\n";
const FACE_PAINT: &str = "#version 330\nflat in vec4 paint; out vec4 dot;\nvoid main() { dot = paint; }\n";
const TOP_CORNERS: &str = "#version 330\nuniform vec2 count; out vec2 spot;\nvoid main() { vec2 at = vec2(gl_VertexID & 1, gl_VertexID >> 1); spot = at * count; gl_Position = vec4(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0); }\n";
const TOP_PAINT: &str = "#version 330\nuniform sampler2D dots; uniform vec2 count; in vec2 spot; out vec4 dot;\nvoid main() { vec2 near = floor(spot + 0.5); vec2 off = clamp((spot - near) / fwidth(spot), -0.5, 0.5); dot = texture(dots, (near + off) / count); }\n";

pub struct Canvas {
    size: (i32, i32),
    samples: i32,
    many: [u32; 2],
    flat: [u32; 2],
    faces: u32,
    face_size: i32,
    tops: u32,
    top_count: i32,
    dots: (u32, (usize, usize)),
    over: (u32, (usize, usize)),
    points: [u32; 2],
    inners: u32,
    inner_size: i32,
    inner: ([u32; 2], i32),
    inks: u32,
    nothing: u32,
}

fn place(at: usize) -> *const c_void {
    at as *const c_void
}

fn corners(gl: &Gl) -> [u32; 2] {
    let points = [gl.one(Gl::GenVertexArrays), gl.one(Gl::GenBuffers)];
    gl.BindVertexArray(points[0]);
    gl.BindBuffer(CORNERS, points[1]);
    gl.EnableVertexAttribArray(0);
    gl.EnableVertexAttribArray(1);
    gl.VertexAttribPointer(0, 2, FLOATS, 0, size_of::<Point>() as i32, place(0));
    gl.VertexAttribPointer(1, 4, BYTES, 1, size_of::<Point>() as i32, place(8));
    points
}

fn texture(gl: &Gl) -> u32 {
    let which = gl.one(Gl::GenTextures);
    gl.BindTexture(TEXTURE, which);
    for (what, to) in [(LESS, LINEAR), (MORE, LINEAR), (ACROSS, TO_THE_EDGE), (DOWN, TO_THE_EDGE)] {
        gl.TexParameteri(TEXTURE, what, to);
    }
    which
}

impl Canvas {
    pub fn new(gl: &Gl) -> Result<Canvas, String> {
        let faces = gl.program(FACE_CORNERS, FACE_PAINT)?;
        let tops = gl.program(TOP_CORNERS, TOP_PAINT)?;
        let inners = gl.program(INNER_CORNERS, FACE_PAINT)?;
        gl.UseProgram(tops);
        gl.Uniform1i(gl.GetUniformLocation(tops, c"dots".as_ptr().cast()), 0);
        Ok(Canvas {
            size: (0, 0),
            samples: gl.number(MOST_SAMPLES).min(SAMPLES),
            many: [gl.one(Gl::GenFramebuffers), gl.one(Gl::GenRenderbuffers)],
            flat: [gl.one(Gl::GenFramebuffers), gl.one(Gl::GenRenderbuffers)],
            faces,
            face_size: gl.GetUniformLocation(faces, c"size".as_ptr().cast()),
            tops,
            top_count: gl.GetUniformLocation(tops, c"count".as_ptr().cast()),
            dots: (texture(gl), (0, 0)),
            over: (texture(gl), (0, 0)),
            points: corners(gl),
            inners,
            inner_size: gl.GetUniformLocation(inners, c"size".as_ptr().cast()),
            inner: (corners(gl), 0),
            inks: texture(gl),
            nothing: gl.one(Gl::GenVertexArrays),
        })
    }

    pub fn fit(&mut self, gl: &Gl, size: (i32, i32)) -> Result<(), String> {
        if self.size == size {
            return Ok(());
        }
        for ([frame, store], samples) in [(self.many, self.samples), (self.flat, 0)] {
            gl.BindRenderbuffer(STORE, store);
            gl.RenderbufferStorageMultisample(STORE, samples, RGBA8, size.0, size.1);
            gl.BindFramebuffer(FRAME, frame);
            gl.FramebufferRenderbuffer(FRAME, FIRST_COLOUR, STORE, store);
            let state = gl.CheckFramebufferStatus(FRAME);
            let error = gl.GetError();
            if state != COMPLETE || error != 0 {
                return Err(format!("OpenGL cannot draw {} x {}: {state:X}, {error:X}", size.0, size.1));
            }
        }
        self.size = size;
        Ok(())
    }

    pub fn lay(&mut self, gl: &Gl, pixels: &[u32], size: (usize, usize)) {
        gl.BindTexture(TEXTURE, self.dots.0);
        gl.TexImage2D(TEXTURE, 0, RGBA8 as i32, size.0 as i32, size.1 as i32, 0, BGRA, BYTES, pixels.as_ptr().cast());
        self.dots.1 = size;
    }

    pub fn mount(&mut self, gl: &Gl, points: &[Point], colours: &[[u8; 3]]) {
        self.inner.1 = points.len() as i32;
        if points.is_empty() {
            return;
        }
        gl.BindBuffer(CORNERS, self.inner.0[1]);
        gl.BufferData(CORNERS, size_of_val(points) as isize, points.as_ptr().cast(), EACH_TIME);
        let inks: Vec<u32> = colours.iter().map(|one| 0xFF00_0000 | colour(*one)).collect();
        gl.BindTexture(TEXTURE, self.inks);
        gl.TexImage2D(TEXTURE, 0, RGBA8 as i32, inks.len() as i32, 1, 0, BGRA, BYTES, inks.as_ptr().cast());
    }

    pub fn cover(&mut self, gl: &Gl, over: Option<&Picture>) {
        self.over.1 = over.map_or((0, 0), |over| (over.width, over.height));
        if let Some(over) = over {
            let pixels: Vec<u32> = over.pixels.iter().map(|dot| if dot >> 24 == 0xFF { *dot } else { 0 }).collect();
            gl.BindTexture(TEXTURE, self.over.0);
            gl.TexImage2D(TEXTURE, 0, RGBA8 as i32, over.width as i32, over.height as i32, 0, BGRA, BYTES, pixels.as_ptr().cast());
        }
    }

    pub fn draw(&mut self, gl: &Gl, points: &[Point], rows: [i32; 2], dots: (usize, usize)) {
        let (width, height) = self.size;
        gl.BindFramebuffer(FRAME, self.many[0]);
        gl.Viewport(0, 0, width, height);
        gl.Disable(SCISSOR);
        gl.Disable(BLEND);
        gl.ClearColor(0.0, 0.0, 0.0, 1.0);
        gl.Clear(COLOURS);
        gl.Enable(SCISSOR);
        gl.Scissor(0, height - rows[1], width, rows[1] - rows[0]);
        gl.UseProgram(self.faces);
        gl.Uniform2f(self.face_size, width as f32, height as f32);
        gl.BindVertexArray(self.points[0]);
        gl.BindBuffer(CORNERS, self.points[1]);
        gl.BufferData(CORNERS, size_of_val(points) as isize, points.as_ptr().cast(), EACH_TIME);
        gl.DrawArrays(TRIANGLES, 0, points.len() as i32);
        if self.inner.1 > 0 {
            gl.UseProgram(self.inners);
            gl.Uniform2f(self.inner_size, dots.0 as f32, dots.1 as f32);
            gl.BindTexture(TEXTURE, self.inks);
            gl.BindVertexArray(self.inner.0[0]);
            gl.DrawArrays(TRIANGLES, 0, self.inner.1);
        }
        gl.Disable(SCISSOR);
        gl.BindFramebuffer(FROM, self.many[0]);
        gl.BindFramebuffer(INTO, self.flat[0]);
        gl.BlitFramebuffer(0, 0, width, height, 0, 0, width, height, COLOURS, NEAREST);
        gl.BindFramebuffer(FRAME, self.flat[0]);
        gl.Enable(BLEND);
        gl.BlendFunc(ONE, ONE_MINUS_SOURCE);
        gl.UseProgram(self.tops);
        gl.BindVertexArray(self.nothing);
        for (which, size) in [self.dots, self.over] {
            if size.0 > 0 {
                gl.Uniform2f(self.top_count, size.0 as f32, size.1 as f32);
                gl.BindTexture(TEXTURE, which);
                gl.DrawArrays(TRIANGLE_STRIP, 0, 4);
            }
        }
        gl.Disable(BLEND);
    }

    pub fn out(&self, gl: &Gl) {
        let (width, height) = self.size;
        gl.BindFramebuffer(FROM, self.flat[0]);
        gl.BindFramebuffer(INTO, 0);
        gl.BlitFramebuffer(0, 0, width, height, 0, 0, width, height, COLOURS, NEAREST);
    }

    pub fn read(&self, gl: &Gl) -> (usize, usize, Vec<u32>) {
        let (width, height) = (self.size.0 as usize, self.size.1 as usize);
        let mut upside = vec![0u32; width * height];
        gl.BindFramebuffer(FROM, self.flat[0]);
        gl.PixelStorei(PACK, 4);
        gl.ReadPixels(0, 0, width as i32, height as i32, BGRA, BYTES, upside.as_mut_ptr().cast());
        let pixels = upside.chunks_exact(width).rev().flatten().map(|dot| dot & 0xFF_FFFF).collect();
        (width, height, pixels)
    }
}
