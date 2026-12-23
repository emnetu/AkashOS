use wasm_bindgen::{JsCast, JsValue};
use web_sys::{
    HtmlCanvasElement, WebGl2RenderingContext as Gl, WebGlProgram, WebGlShader,
    WebGlUniformLocation as Uniform,
};

use crate::motion::{Cell, Rect};

const POINTS: i32 = 9600;

pub(super) struct Gpu {
    gl: Gl,
    screen: Uniform,
    home: Uniform,
    pointer: Uniform,
    motion: Uniform,
    card: Uniform,
    radius: Uniform,
    ink: Uniform,
    glint: Uniform,
    light: Uniform,
    stones: Uniform,
    count: Uniform,
}

fn compile(gl: &Gl, kind: u32, source: &str) -> Result<WebGlShader, String> {
    let shader = gl.create_shader(kind).ok_or("No shader available")?;
    gl.shader_source(&shader, source);
    gl.compile_shader(&shader);
    if gl
        .get_shader_parameter(&shader, Gl::COMPILE_STATUS)
        .is_truthy()
    {
        Ok(shader)
    } else {
        Err(gl
            .get_shader_info_log(&shader)
            .unwrap_or_else(|| "Could not compile the swarm shader".into()))
    }
}

fn program(gl: &Gl) -> Result<WebGlProgram, String> {
    let program = gl.create_program().ok_or("No WebGL program available")?;
    for (kind, source) in [
        (Gl::VERTEX_SHADER, include_str!("fold.vert")),
        (Gl::FRAGMENT_SHADER, include_str!("ink.frag")),
    ] {
        let shader = compile(gl, kind, source)?;
        gl.attach_shader(&program, &shader);
        gl.delete_shader(Some(&shader));
    }
    gl.link_program(&program);
    if gl
        .get_program_parameter(&program, Gl::LINK_STATUS)
        .is_truthy()
    {
        Ok(program)
    } else {
        Err(gl
            .get_program_info_log(&program)
            .unwrap_or_else(|| "Could not link the swarm shader".into()))
    }
}

impl Gpu {
    pub fn new(canvas: &HtmlCanvasElement) -> Result<Self, String> {
        let options = js_sys::Object::new();
        for name in ["depth", "antialias"] {
            js_sys::Reflect::set(&options, &name.into(), &JsValue::FALSE)
                .map_err(|_| "Could not set WebGL options")?;
        }
        let gl = canvas
            .get_context_with_context_options("webgl2", &options)
            .map_err(|_| "The browser denied WebGL access")?
            .and_then(|context| context.dyn_into::<Gl>().ok())
            .ok_or("WebGL 2 is unavailable")?;
        let program = program(&gl)?;
        gl.use_program(Some(&program));
        gl.enable(Gl::BLEND);
        gl.blend_func(Gl::ONE, Gl::ONE_MINUS_SRC_ALPHA);
        let uniform = |name: &str| {
            gl.get_uniform_location(&program, name)
                .ok_or_else(|| format!("Missing swarm uniform {name}"))
        };
        Ok(Self {
            screen: uniform("screen")?,
            home: uniform("home")?,
            pointer: uniform("pointer")?,
            motion: uniform("motion")?,
            card: uniform("card")?,
            radius: uniform("radius")?,
            ink: uniform("ink")?,
            glint: uniform("glint")?,
            light: uniform("light")?,
            stones: uniform("stones[0]")?,
            count: uniform("count")?,
            gl,
        })
    }

    pub fn resize(&self, canvas: &HtmlCanvasElement, width: u32, height: u32) {
        if (canvas.width(), canvas.height()) != (width, height) {
            canvas.set_width(width);
            canvas.set_height(height);
        }
        self.gl.viewport(0, 0, width as i32, height as i32);
    }

    pub fn palette(&self, ink: [f32; 3], glint: [f32; 3], light: [f32; 2]) {
        self.gl.uniform3fv_with_f32_array(Some(&self.ink), &ink);
        self.gl.uniform3fv_with_f32_array(Some(&self.glint), &glint);
        self.gl.uniform2fv_with_f32_array(Some(&self.light), &light);
    }

    pub fn avoid(&self, pins: &[Rect]) {
        let mut stones = [0.0; 4 * 8];
        for (stone, rect) in stones.as_chunks_mut::<4>().0.iter_mut().zip(pins) {
            let (x, y) = rect.centre();
            stone.copy_from_slice(&[x, y, rect.w / 2.0, rect.h / 2.0]);
        }
        self.gl
            .uniform4fv_with_f32_array(Some(&self.stones), &stones);
        self.gl
            .uniform1i(Some(&self.count), pins.len().min(8) as i32);
    }

    pub fn begin(&self, screen: [f32; 4], pointer: [f32; 2]) {
        let gl = &self.gl;
        gl.clear(Gl::COLOR_BUFFER_BIT);
        gl.uniform4fv_with_f32_array(Some(&self.screen), &screen);
        gl.uniform2fv_with_f32_array(Some(&self.pointer), &pointer);
    }

    pub fn air(&self, home: [f32; 3], spread: f32, alpha: f32, alarm: f32) {
        self.gl.uniform3fv_with_f32_array(Some(&self.home), &home);
        self.gl
            .uniform4f(Some(&self.motion), spread, 0.0, alpha, alarm);
        self.gl.draw_arrays(Gl::POINTS, 0, POINTS);
    }

    pub fn paper(
        &self,
        home: [f32; 3],
        spread: f32,
        cells: &[Cell],
        progress: impl Fn(&Cell) -> (f32, f32),
    ) {
        let gl = &self.gl;
        gl.uniform3fv_with_f32_array(Some(&self.home), &home);
        // Each contiguous run of vertex ids keeps its own path through the air.
        let share = |c: &Cell| c.weight * (c.rect.w * c.rect.h).sqrt();
        let total: f32 = cells.iter().map(share).sum();
        let mut first = 0;
        let mut weight = 0.0;
        for cell in cells {
            weight += share(cell);
            let end = (POINTS as f32 * (weight / total)).round() as i32;
            let (gather, opacity) = progress(cell);
            if opacity > 0.0 && end > first {
                let (x, y) = cell.rect.centre();
                gl.uniform4f(Some(&self.motion), spread, gather, opacity, 0.0);
                gl.uniform4f(Some(&self.card), x, y, cell.rect.w / 2.0, cell.rect.h / 2.0);
                gl.uniform1f(Some(&self.radius), cell.radius);
                gl.draw_arrays(Gl::POINTS, first, end - first);
            }
            first = end;
        }
    }
}
