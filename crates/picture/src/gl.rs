use std::ffi::c_void;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{GetDC, ReleaseDC, HDC};
use windows_sys::Win32::Graphics::OpenGL::{
    wglCreateContext, wglDeleteContext, wglGetProcAddress, wglMakeCurrent, ChoosePixelFormat, SetPixelFormat, SwapBuffers, HGLRC, PFD_DOUBLEBUFFER, PFD_DRAW_TO_WINDOW, PFD_MAIN_PLANE, PFD_SUPPORT_OPENGL, PFD_TYPE_RGBA, PIXELFORMATDESCRIPTOR,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

pub const TRIANGLES: u32 = 4;
pub const TRIANGLE_STRIP: u32 = 5;
pub const ONE: u32 = 1;
pub const ONE_MINUS_SOURCE: u32 = 0x0303;
pub const BLEND: u32 = 0x0BE2;
pub const SCISSOR: u32 = 0x0C11;
pub const PACK: u32 = 0x0D05;
pub const TEXTURE: u32 = 0x0DE1;
pub const BYTES: u32 = 0x1401;
pub const FLOATS: u32 = 0x1406;
pub const RENDERER: u32 = 0x1F01;
pub const LINEAR: i32 = 0x2601;
pub const NEAREST: u32 = 0x2600;
pub const LESS: u32 = 0x2801;
pub const MORE: u32 = 0x2800;
pub const ACROSS: u32 = 0x2802;
pub const DOWN: u32 = 0x2803;
pub const COLOURS: u32 = 0x4000;
pub const RGBA8: u32 = 0x8058;
pub const TO_THE_EDGE: i32 = 0x812F;
pub const BGRA: u32 = 0x80E1;
pub const CORNERS: u32 = 0x8892;
pub const EACH_TIME: u32 = 0x88E0;
pub const OF_FACES: u32 = 0x8B30;
pub const OF_CORNERS: u32 = 0x8B31;
pub const COMPILED: u32 = 0x8B81;
pub const LINKED: u32 = 0x8B82;
pub const FROM: u32 = 0x8CA8;
pub const INTO: u32 = 0x8CA9;
pub const COMPLETE: u32 = 0x8CD5;
pub const FIRST_COLOUR: u32 = 0x8CE0;
pub const FRAME: u32 = 0x8D40;
pub const STORE: u32 = 0x8D41;
pub const MOST_SAMPLES: u32 = 0x8D57;

fn find(name: &str) -> Result<*const c_void, String> {
    let bytes = name.as_ptr();
    let own = unsafe { wglGetProcAddress(bytes) }.map(|there| there as usize).filter(|there| !matches!(*there as isize, -1..=3));
    let found = own.or_else(|| unsafe { GetProcAddress(GetModuleHandleA(c"opengl32.dll".as_ptr().cast()), bytes) }.map(|there| there as usize));
    found.map(|there| there as *const c_void).ok_or_else(|| format!("OpenGL has no {}", name.trim_end_matches('\0')))
}

macro_rules! gl {
    ($($name:ident($($arg:ident: $kind:ty),*) $(-> $out:ty)?;)*) => {
        #[allow(non_snake_case)]
        pub struct Gl {
            $($name: unsafe extern "system" fn($($kind),*) $(-> $out)?,)*
        }

        #[allow(non_snake_case, clippy::too_many_arguments, clippy::missing_transmute_annotations)]
        impl Gl {
            fn load() -> Result<Gl, String> {
                Ok(Gl { $($name: unsafe { std::mem::transmute(find(concat!("gl", stringify!($name), "\0"))?) },)* })
            }

            $(pub fn $name(&self, $($arg: $kind),*) $(-> $out)? {
                unsafe { (self.$name)($($arg),*) }
            })*
        }
    };
}

gl! {
    AttachShader(program: u32, shader: u32);
    BindBuffer(target: u32, which: u32);
    BindFramebuffer(target: u32, which: u32);
    BindRenderbuffer(target: u32, which: u32);
    BindTexture(target: u32, which: u32);
    BindVertexArray(which: u32);
    BlendFunc(source: u32, target: u32);
    BlitFramebuffer(a: i32, b: i32, c: i32, d: i32, e: i32, f: i32, g: i32, h: i32, what: u32, how: u32);
    BufferData(target: u32, size: isize, from: *const c_void, usage: u32);
    CheckFramebufferStatus(target: u32) -> u32;
    Clear(what: u32);
    ClearColor(red: f32, green: f32, blue: f32, cover: f32);
    CompileShader(shader: u32);
    CreateProgram() -> u32;
    CreateShader(kind: u32) -> u32;
    Disable(what: u32);
    DrawArrays(mode: u32, first: i32, count: i32);
    Enable(what: u32);
    EnableVertexAttribArray(which: u32);
    Finish();
    FramebufferRenderbuffer(target: u32, place: u32, kind: u32, which: u32);
    GenBuffers(count: i32, to: *mut u32);
    GenFramebuffers(count: i32, to: *mut u32);
    GenRenderbuffers(count: i32, to: *mut u32);
    GenTextures(count: i32, to: *mut u32);
    GenVertexArrays(count: i32, to: *mut u32);
    GetError() -> u32;
    GetIntegerv(what: u32, to: *mut i32);
    GetProgramInfoLog(program: u32, most: i32, len: *mut i32, to: *mut u8);
    GetProgramiv(program: u32, what: u32, to: *mut i32);
    GetShaderInfoLog(shader: u32, most: i32, len: *mut i32, to: *mut u8);
    GetShaderiv(shader: u32, what: u32, to: *mut i32);
    GetString(what: u32) -> *const i8;
    GetUniformLocation(program: u32, name: *const u8) -> i32;
    LinkProgram(program: u32);
    PixelStorei(what: u32, to: i32);
    ReadPixels(x: i32, y: i32, width: i32, height: i32, format: u32, kind: u32, to: *mut c_void);
    RenderbufferStorageMultisample(target: u32, samples: i32, format: u32, width: i32, height: i32);
    Scissor(x: i32, y: i32, width: i32, height: i32);
    ShaderSource(shader: u32, count: i32, texts: *const *const u8, lengths: *const i32);
    TexImage2D(target: u32, level: i32, inside: i32, width: i32, height: i32, border: i32, format: u32, kind: u32, from: *const c_void);
    TexParameteri(target: u32, what: u32, to: i32);
    Uniform1i(place: i32, to: i32);
    Uniform2f(place: i32, a: f32, b: f32);
    UseProgram(program: u32);
    VertexAttribPointer(which: u32, count: i32, kind: u32, normal: u8, each: i32, from: *const c_void);
    Viewport(x: i32, y: i32, width: i32, height: i32);
}

impl Gl {
    pub fn text(&self, what: u32) -> String {
        let text = self.GetString(what);
        if text.is_null() { String::new() } else { unsafe { std::ffi::CStr::from_ptr(text) }.to_string_lossy().into_owned() }
    }

    pub fn number(&self, what: u32) -> i32 {
        let mut value = 0;
        self.GetIntegerv(what, &mut value);
        value
    }

    fn shader(&self, kind: u32, text: &str) -> Result<u32, String> {
        let shader = self.CreateShader(kind);
        self.ShaderSource(shader, 1, &text.as_ptr(), &(text.len() as i32));
        self.CompileShader(shader);
        let (mut good, mut log, mut len) = (0, vec![0u8; 1024], 0);
        self.GetShaderiv(shader, COMPILED, &mut good);
        self.GetShaderInfoLog(shader, log.len() as i32, &mut len, log.as_mut_ptr());
        if good != 0 { Ok(shader) } else { Err(String::from_utf8_lossy(&log[..len.max(0) as usize]).into_owned()) }
    }

    pub fn program(&self, corners: &str, faces: &str) -> Result<u32, String> {
        let program = self.CreateProgram();
        self.AttachShader(program, self.shader(OF_CORNERS, corners)?);
        self.AttachShader(program, self.shader(OF_FACES, faces)?);
        self.LinkProgram(program);
        let (mut good, mut log, mut len) = (0, vec![0u8; 1024], 0);
        self.GetProgramiv(program, LINKED, &mut good);
        self.GetProgramInfoLog(program, log.len() as i32, &mut len, log.as_mut_ptr());
        if good != 0 { Ok(program) } else { Err(String::from_utf8_lossy(&log[..len.max(0) as usize]).into_owned()) }
    }

    pub fn one(&self, make: fn(&Gl, i32, *mut u32)) -> u32 {
        let mut which = 0;
        make(self, 1, &mut which);
        which
    }
}

pub struct Context {
    window: HWND,
    dc: HDC,
    context: HGLRC,
    pub gl: Gl,
    interval: Option<unsafe extern "system" fn(i32) -> i32>,
}

impl Context {
    pub fn new(window: HWND) -> Result<Context, String> {
        let wrong = |what: &str| format!("{what}: {}", std::io::Error::last_os_error());
        unsafe {
            let dc = GetDC(window);
            let form = PIXELFORMATDESCRIPTOR {
                nSize: size_of::<PIXELFORMATDESCRIPTOR>() as u16,
                nVersion: 1,
                dwFlags: PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER,
                iPixelType: PFD_TYPE_RGBA,
                cColorBits: 32,
                iLayerType: PFD_MAIN_PLANE as u8,
                ..std::mem::zeroed()
            };
            let which = ChoosePixelFormat(dc, &form);
            if which == 0 || SetPixelFormat(dc, which, &form) == 0 {
                ReleaseDC(window, dc);
                return Err(wrong("no form of dots for OpenGL"));
            }
            let context = wglCreateContext(dc);
            if context.is_null() || wglMakeCurrent(dc, context) == 0 {
                ReleaseDC(window, dc);
                return Err(wrong("no OpenGL"));
            }
            let interval = wglGetProcAddress(c"wglSwapIntervalEXT".as_ptr().cast()).map(|there| std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(i32) -> i32>(there));
            match Gl::load() {
                Ok(gl) => Ok(Context { window, dc, context, gl, interval }),
                Err(why) => {
                    wglMakeCurrent(null_mut(), null_mut());
                    wglDeleteContext(context);
                    ReleaseDC(window, dc);
                    Err(why)
                }
            }
        }
    }

    pub fn every(&self, refreshes: i32) -> bool {
        self.interval.is_some_and(|set| unsafe { set(refreshes) } != 0)
    }

    pub fn show(&self) {
        unsafe { SwapBuffers(self.dc) };
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        unsafe {
            wglMakeCurrent(null_mut(), null_mut());
            wglDeleteContext(self.context);
            ReleaseDC(self.window, self.dc);
        }
    }
}
