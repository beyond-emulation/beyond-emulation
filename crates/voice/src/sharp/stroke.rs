pub struct Stroke {
    zoom: usize,
    from: (f32, f32),
    way: (f32, f32),
    pub sides: [(i32, i32); 2],
}

impl Stroke {
    pub fn new([x0, y0, x1, y1]: [i32; 4], zoom: usize) -> Stroke {
        let much = zoom as f32;
        let way = ((x1 - x0) as f32 * much, (y1 - y0) as f32 * much);
        let sides = if way.0.abs() >= way.1.abs() { [(0, -1), (0, 1)] } else { [(-1, 0), (1, 0)] };
        Stroke { zoom, from: ((x0 as f32 + 0.5) * much, (y0 as f32 + 0.5) * much), way, sides }
    }

    fn past(&self, (x, y): (f32, f32)) -> bool {
        let (x, y) = (x - self.from.0, y - self.from.1);
        if self.sides[0].0 == 0 { y >= x * self.way.1 / self.way.0 } else { x >= y * self.way.0 / self.way.1 }
    }

    pub fn side_of(&self, x: i32, y: i32) -> usize {
        self.past(((x as f32 + 0.5) * self.zoom as f32, (y as f32 + 0.5) * self.zoom as f32)) as usize
    }

    fn each(&self, x: i32, y: i32, much: impl Fn((f32, f32)) -> u8) -> Vec<u8> {
        let (x, y) = (x as f32 * self.zoom as f32 + 0.5, y as f32 * self.zoom as f32 + 0.5);
        (0..self.zoom * self.zoom).map(|n| much((x + (n % self.zoom) as f32, y + (n / self.zoom) as f32))).collect()
    }

    pub fn beside(&self, x: i32, y: i32, side: usize) -> Vec<u8> {
        self.each(x, y, |part| if self.past(part) as usize == side { 255 } else { 0 })
    }

    pub fn cover(&self, x: i32, y: i32) -> Vec<u8> {
        let long = self.way.0 * self.way.0 + self.way.1 * self.way.1;
        self.each(x, y, |(x, y)| {
            let (x, y) = (x - self.from.0, y - self.from.1);
            let along = ((x * self.way.0 + y * self.way.1) / long).clamp(0.0, 1.0);
            let far = ((x - along * self.way.0).powi(2) + (y - along * self.way.1).powi(2)).sqrt();
            ((self.zoom as f32 / 2.0 + 0.5 - far).clamp(0.0, 1.0) * 255.0) as u8
        })
    }
}
