use windows_sys::Win32::Foundation::RECT;

#[derive(Clone, Copy)]
pub(crate) struct Slider {
    pub lane: RECT,
    pub at: i32,
    pub most: i32,
}

impl Slider {
    fn high(&self) -> i64 {
        (self.lane.bottom - self.lane.top).max(1) as i64
    }

    fn whole(&self) -> i64 {
        self.most.max(0) as i64 + self.high()
    }

    pub fn thumb(&self) -> RECT {
        let of = |part: i64| (part * self.high() / self.whole()) as i32;
        let top = self.lane.top + of(self.at as i64);
        RECT { top, bottom: top + of(self.high()), ..self.lane }
    }

    pub fn grip(&self, y: i32) -> i32 {
        let thumb = self.thumb();
        if (thumb.top..thumb.bottom).contains(&y) { y - thumb.top } else { (thumb.bottom - thumb.top) / 2 }
    }

    pub fn pulled(&self, y: i32, grip: i32) -> i32 {
        ((y - grip - self.lane.top) as i64 * self.whole() / self.high()).clamp(0, self.most.max(0) as i64) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slider(at: i32, most: i32) -> Slider {
        Slider { lane: RECT { left: 5, top: 100, right: 11, bottom: 500 }, at, most }
    }

    #[test]
    fn the_thumb_stays_in_its_lane() {
        let ends = |at: i32, most: i32| (slider(at, most).thumb().top, slider(at, most).thumb().bottom);
        assert_eq!((ends(0, 400), ends(400, 400), ends(200, 400)), ((100, 300), (300, 500), (200, 400)));
        assert_eq!(ends(0, 0), (100, 500));
        let thumb = slider(0, 400).thumb();
        assert_eq!((thumb.left, thumb.right), (5, 11));
    }

    #[test]
    fn a_pull_moves_what_is_under_the_hand() {
        let slider = slider(200, 400);
        assert_eq!((slider.grip(250), slider.grip(480)), (50, 100));
        assert_eq!(slider.pulled(250, slider.grip(250)), 200);
        assert_eq!((slider.pulled(300, 50), slider.pulled(-900, 50), slider.pulled(9000, 50)), (300, 0, 400));
    }
}
