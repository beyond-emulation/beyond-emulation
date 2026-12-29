use crate::canvas::{Canvas, LEFT, LINES, MIDDLE, RIGHT};
use crate::loose::LEAST;
use crate::page::{size_of_room, Act, Page, Size, Tab, DARK, DIM, EDGE, FOLLOWED, HEAD, INK, LANE, LIT, OVER, OWN, PAPER, QUIET};
use crate::scale::scaled;
use crate::slider::Slider;
use session::Picture;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::{FW_NORMAL, FW_SEMIBOLD};

const LIST: i32 = 312;
const ROW: i32 = 19;
const READABLE: i32 = 560;
const PLAIN_WIDE: i32 = 640;
const TURNS: i32 = 140;
const STATE: i32 = 290;

pub(crate) struct Sheet {
    page: usize,
    across: i32,
    size: Size,
    made: Result<Vec<u32>, String>,
}

impl Page {
    pub(crate) fn at(&self) -> usize {
        self.kept.page.max(1) - 1
    }

    pub(crate) fn go_there(&mut self) {
        let (book, name) = (self.now.spot.book, self.now.spot.name.clone());
        if let Some(page) = self.now.spot.page.filter(|&page| (book, page) != (self.book, self.at())) {
            println!("the game is at: {name}");
            self.opens(book);
            self.turn_to(page + 1);
        }
    }

    pub(crate) fn takes_booklet(&mut self) {
        let was = std::mem::take(&mut self.manual.file);
        self.book = self.guide.manual.opens_with(&self.kept.book);
        self.manual = self.guide.manual.0.get(self.book).cloned().unwrap_or_default();
        if !self.kept.book.is_empty() && self.kept.book != self.manual.file {
            (self.kept.page, self.kept.down) = self.kept.places.remove(&self.manual.file).unwrap_or((1, 0.0));
        }
        self.kept.book.clone_from(&self.manual.file);
        self.kept.page = self.kept.page.clamp(1, self.manual.pages().max(1));
        if self.manual.file != was {
            self.whole = None;
            self.sheets.clear();
            (self.picks, self.is_turned, self.listed) = (false, true, 0);
        }
    }

    pub(crate) fn opens(&mut self, book: usize) {
        let Some(file) = self.guide.manual.0.get(book).filter(|booklet| booklet.is_there() && book != self.book).map(|booklet| booklet.file.clone()) else { return };
        self.kept.places.insert(std::mem::take(&mut self.kept.book), (self.kept.page, self.kept.down));
        (self.kept.page, self.kept.down) = self.kept.places.remove(&file).unwrap_or((1, 0.0));
        self.kept.book = file;
        self.takes_booklet();
        self.touched();
        println!("the booklet {} is open", self.manual.label);
    }

    pub(crate) fn opens_by_hand(&mut self, book: usize) {
        if book != self.book {
            self.stays();
            self.opens(book);
        }
    }

    fn stays(&mut self) {
        if self.guide.key().is_some() && std::mem::take(&mut self.kept.follows) {
            println!("the manual stays where the player turns it");
        }
    }

    fn drawn_wide(&self) -> usize {
        self.manual.drawn_for(self.across())
    }

    fn across(&self) -> i32 {
        size_of_room(&self.view()).0.max(1)
    }

    pub(crate) fn open_whole(&mut self) -> &Result<Picture, String> {
        let (page, wide) = (self.at(), self.drawn_wide());
        if self.whole.as_ref().is_none_or(|(which, _)| *which != (page, wide)) {
            self.whole = Some(((page, wide), self.manual.picture(page, wide)));
        }
        &self.whole.as_ref().unwrap().1
    }

    pub(crate) fn has_list(&self) -> bool {
        size_of_room(&self.room).0 >= self.u(LIST + LANE * 2 + READABLE)
    }

    pub(crate) fn beside_list(&self) -> i32 {
        if self.tab() == Tab::Manual && self.has_list() { self.u(LIST) } else { 0 }
    }

    pub(crate) fn shelf(&self) -> Option<i32> {
        let body = self.body();
        let across = (body.right - body.left - self.u(LANE) * 2).max(0) as usize;
        let page = (across * self.shape.1 / self.shape.0) as i32 + self.u(EDGE) * 2;
        let rows = self.manual.chapters.len() as i32 * self.u(ROW) + self.u(EDGE);
        (!self.has_list() && body.bottom - body.top - page >= rows).then_some(body.top + page)
    }

    pub(crate) fn fitted(&self, (from_wide, from_high): (usize, usize)) -> Size {
        let across = self.across() as usize;
        let (high, most) = (across * from_high / from_wide.max(1), across * self.shape.1 / self.shape.0);
        let (wide, high) = if high > most { (most * from_wide / from_high.max(1), most) } else { (across, high) };
        (wide.max(1) as i32, high.max(1) as i32)
    }

    pub(crate) fn shelf_rows(&self) -> i32 {
        i32::from(self.guide.manual.is_shelf())
    }

    pub(crate) fn natural(&self, high: i32) -> i32 {
        if !self.guide.manual.has_pages() {
            return self.u(PLAIN_WIDE);
        }
        let page = |rows: i32| ((high - self.u(HEAD) * (rows + self.shelf_rows()) - self.u(EDGE) * 2).max(1) as usize * self.shape.0 / self.shape.1) as i32;
        let wide = if page(2) >= self.u(READABLE) { page(2) + self.u(LANE * 2 + LIST) } else { page(if self.is_loose { 4 } else { self.above() + 2 }) + self.u(LANE * 2) };
        wide.max(self.u(LEAST))
    }

    pub(crate) fn too_high(&self) -> i32 {
        let from = match &self.whole {
            Some((_, Ok(picture))) => (picture.width, picture.height),
            _ => self.shape,
        };
        self.fitted(from).1 - size_of_room(&self.view()).1
    }

    pub(crate) fn turn_to(&mut self, page: usize) {
        let page = page.clamp(1, self.manual.pages().max(1));
        let is_new = page != self.kept.page;
        (self.kept.page, self.kept.down) = (page, 0.0);
        self.is_turned = true;
        self.touched();
        if is_new {
            println!("the manual shows printed page {:?}, picture {page} of {}", self.manual.printed(page - 1), self.manual.pages());
        }
    }

    pub(crate) fn turn_by_hand(&mut self, page: usize) {
        self.stays();
        self.turn_to(page);
    }

    fn make(&mut self, page: usize) {
        let own;
        let whole = if page == self.at() {
            self.open_whole();
            &self.whole.as_ref().unwrap().1
        } else {
            own = self.manual.picture(page, self.drawn_wide());
            &own
        };
        let size = whole.as_ref().map_or((1, 1), |picture| self.fitted((picture.width, picture.height)));
        let made = whole.as_ref().map(|picture| scaled(picture, (size.0 as usize, size.1 as usize))).map_err(String::clone);
        self.sheets.push(Sheet { page, across: self.across(), size, made });
    }

    fn has(&self, page: usize) -> bool {
        let across = self.across();
        self.sheets.iter().any(|sheet| sheet.page == page && (sheet.across == across || sheet.made.is_err()))
    }

    pub(crate) fn looks_ahead(&mut self) -> bool {
        if !self.shown || self.held.is_some() || self.stale {
            return self.stale && self.shown;
        }
        if self.tab() != Tab::Manual || self.manual.pages() == 0 {
            return false;
        }
        let (at, last) = (self.at(), self.manual.pages() - 1);
        let near = [(at + 1).min(last), at.saturating_sub(1)];
        let Some(page) = near.into_iter().find(|&page| !self.has(page)) else { return false };
        self.make(page);
        true
    }

    pub(crate) fn draw_manual(&mut self, canvas: &mut Canvas) {
        let (wide, high) = canvas.size;
        if self.shelf_rows() > 0 {
            self.draw_shelf(canvas, wide);
        }
        if self.manual.pages() == 0 {
            let room = RECT { left: self.u(LANE), top: self.heads() + self.u(LANE), right: wide - self.u(LANE), bottom: high };
            return canvas.write(&format!("{}.", self.guide.manual.missing(self.book)), room, (self.u(16), FW_NORMAL), QUIET, LINES);
        }
        let (at, across) = (self.at(), self.across());
        self.sheets.retain(|sheet| sheet.page.abs_diff(at) <= 1 && (sheet.across == across || sheet.made.is_err()));
        if !self.has(at) {
            self.make(at);
        }
        self.open_whole();
        let heads = self.heads();
        if self.has_list() {
            self.draw_list(canvas, RECT { left: 0, top: heads, right: self.u(LIST), bottom: high });
        } else if let Some(top) = self.shelf() {
            self.draw_list(canvas, RECT { left: 0, top, right: wide, bottom: high });
        }
        self.draw_page(canvas);
        self.draw_turns(canvas, wide);
    }

    fn draw_shelf(&mut self, canvas: &Canvas, wide: i32) {
        let top = self.u(HEAD) * self.above();
        let row = RECT { left: 0, top, right: wide, bottom: top + self.u(HEAD) };
        let all: Vec<_> = self.guide.manual.there().map(|(which, booklet)| (which, booklet.label.clone())).collect();
        let (mut letters, mut gap) = (self.u(15), self.u(24));
        let across = |letters: i32, gap: i32| all.iter().map(|(_, name)| canvas.width(name, (letters, FW_NORMAL)) + gap).sum::<i32>();
        while letters > self.u(9) && across(letters, gap) > wide - self.u(EDGE) {
            (letters, gap) = (letters - 1, (gap - self.u(2)).max(self.u(6)));
        }
        canvas.fill(row, PAPER);
        let mut left = self.u(EDGE) / 2;
        for (which, name) in all {
            let room = RECT { left, right: left + canvas.width(&name, (letters, FW_NORMAL)) + gap, ..row };
            let act = Act::Book(which);
            let (is_open, is_over) = (which == self.book, self.over == Some(act));
            let face = RECT { left: room.left + self.u(2), top: room.top + self.u(4), right: room.right - self.u(2), bottom: room.bottom - self.u(4) };
            canvas.fill(face, if is_open { LIT } else if is_over { OVER } else { PAPER });
            canvas.write(&name, room, (letters, FW_NORMAL), if is_open || is_over { INK } else { QUIET }, MIDDLE);
            self.spots.push((room, act));
            left = room.right;
        }
    }

    fn draw_turns(&mut self, canvas: &Canvas, wide: i32) {
        let (head, edge, plain) = (self.u(HEAD), self.u(EDGE), (self.u(16), FW_NORMAL));
        let above = self.above() + self.shelf_rows();
        let row = |number: i32| RECT { left: 0, top: head * number, right: wide, bottom: head * (number + 1) };
        canvas.fill(RECT { top: head * above, bottom: self.heads(), ..row(0) }, PAPER);
        let mut top = row(above);
        let is_larger = self.is_larger();
        if is_larger || self.is_loose || wide >= self.wanted(size_of_room(&self.room).1) {
            let from = wide - canvas.width("Fit page", plain) - edge * 4;
            self.button(canvas, RECT { left: from, ..top }, if is_larger { "Fit page" } else { "Zoom in" }, Act::Size, plain.0);
            top.right = from;
        }
        let is_narrow = !self.has_list();
        let mut turns = if is_narrow { row(above + 1) } else { RECT { left: (top.right - self.u(TURNS) * 3).max(top.left + self.u(STATE)), ..top } };
        self.draw_state(canvas, RECT { left: edge, right: if is_narrow { top.right } else { turns.left }, ..top });
        self.picks &= is_narrow && self.shelf().is_none();
        if is_narrow && self.shelf().is_none() {
            let text = if self.picks { "Back to page" } else { "Chapters" };
            let to = turns.left + canvas.width(text, plain) + edge * 5;
            self.button(canvas, RECT { right: to, ..turns }, text, Act::Chapters, plain.0);
            turns.left = to;
        }
        if self.picks {
            return;
        }
        let part = (turns.right - turns.left) / 3;
        let (back, next) = (RECT { right: turns.left + part, ..turns }, RECT { left: turns.right - part, ..turns });
        let texts = ["\u{2039}  Previous page", "Next page  \u{203A}"];
        let is_tight = texts.iter().any(|text| canvas.width(text, plain) + edge * 3 > part);
        let [before, after] = if is_tight { ["\u{2039}", "\u{203A}"] } else { texts };
        for (room, text, act, is_end) in [(back, before, Act::Before, self.kept.page <= 1), (next, after, Act::Next, self.kept.page >= self.manual.pages())] {
            if is_end {
                canvas.write(text, room, plain, DIM, MIDDLE);
            } else {
                self.button(canvas, room, text, act, plain.0);
            }
        }
        let count = self.manual.printed(self.at()).map_or("Cover".to_string(), |page| format!("Page {page}"));
        canvas.write(&count, RECT { left: turns.left + part, right: turns.right - part, ..turns }, (plain.0, FW_SEMIBOLD), INK, MIDDLE);
    }

    fn draw_state(&mut self, canvas: &Canvas, room: RECT) {
        let Some(key) = self.guide.key().map(str::to_uppercase) else {
            return canvas.write(&self.manual.label, RECT { left: room.left + self.u(EDGE), ..room }, (self.u(16), FW_SEMIBOLD), INK, LEFT);
        };
        let there = self.now.spot.page.and_then(|page| self.guide.manual.called(self.now.spot.book, page));
        let name = &self.now.spot.name;
        let texts = match (self.kept.follows, there) {
            (true, Some(_)) => [format!("Following the game: {name}"), format!("Following: {name}")],
            (true, None) => ["Following the game".into(), "Following the game".into()],
            (false, Some(page)) => [format!("Press {key} to follow the game again ({page}, {name})"), format!("Press {key} to follow the game again")],
            (false, None) => [format!("Press {key} to follow the game again"), format!("{key}: follow the game")],
        };
        let mut letters = self.u(15);
        let wide = room.right - room.left - self.u(EDGE) * 4;
        let text = texts.iter().find(|text| canvas.width(text, (letters, FW_NORMAL)) <= wide).unwrap_or(&texts[1]);
        while letters > self.u(10) && canvas.width(text, (letters, FW_NORMAL)) > wide {
            letters -= 1;
        }
        let (gap, is_lit) = (self.u(4), self.answered.is_some());
        let face = RECT { left: room.left + gap, top: room.top + gap, right: room.right - gap, bottom: room.bottom - gap };
        if self.kept.follows {
            canvas.fill(face, if is_lit { FOLLOWED } else { PAPER });
            canvas.write(text, RECT { left: face.left + gap * 2, ..face }, (letters, FW_NORMAL), if is_lit { PAPER } else { FOLLOWED }, LEFT);
        } else {
            let is_over = self.over == Some(Act::Follow);
            canvas.fill(face, if is_over { QUIET } else { OWN });
            canvas.write(text, RECT { left: face.left + gap * 2, ..face }, (letters, FW_SEMIBOLD), PAPER, LEFT);
            self.spots.push((room, Act::Follow));
        }
    }

    fn draw_page(&mut self, canvas: &mut Canvas) {
        if self.picks && !self.has_list() && self.shelf().is_none() {
            let body = self.body();
            self.draw_list(canvas, body);
            return;
        }
        self.picks = false;
        let (view, top, at) = (self.view(), self.top(), self.at());
        match self.sheets.iter().find(|sheet| sheet.page == at).map(|sheet| (&sheet.made, sheet.size)) {
            Some((Ok(dots), size)) => canvas.lay(dots, size.0 as usize, top as usize, RECT { left: view.left + (view.right - view.left - size.0).max(0) / 2, ..view }),
            Some((Err(why), _)) => canvas.write(&format!("This page could not be opened: {why}"), view, (self.u(16), FW_NORMAL), INK, LINES),
            None => {}
        }
        self.draw_thumb(canvas);
    }

    fn draw_list(&mut self, canvas: &Canvas, room: RECT) {
        canvas.fill(room, PAPER);
        let room = RECT { right: room.right.min(room.left + self.u(LIST + HEAD)), ..room };
        let (edge, many) = (self.u(EDGE), self.manual.chapters.len() as i32);
        let high = room.bottom - room.top - edge;
        let row = (high / many.max(1)).clamp(self.u(ROW), self.u(28));
        let letters = (row * 5 / 9).min(self.u(15));
        let now = self.manual.chapter_at(self.at());
        if std::mem::take(&mut self.is_turned) {
            self.listed = self.listed.max(row * (now as i32 + 1) - high).min(row * now as i32);
        }
        let most = (row * many - high).max(0);
        self.listed = self.listed.clamp(0, most);
        let end = room.right - if most > 0 { self.u(LANE) } else { 0 };
        let is_begun = self.manual.chapters.first().is_some_and(|_| self.at() >= self.manual.page_of(0));
        for chapter in 0..many as usize {
            let top = room.top + chapter as i32 * row - self.listed;
            if top < room.top || top + row > room.bottom {
                continue;
            }
            let line = RECT { left: room.left, top, right: end, bottom: top + row };
            canvas.fill(line, if is_begun && chapter == now { LIT } else if self.over == Some(Act::Chapter(chapter)) { OVER } else { PAPER });
            let (name, page) = &self.manual.chapters[chapter];
            let number = RECT { left: end - self.u(34), right: end - edge, ..line };
            canvas.write(&page.to_string(), number, (letters, FW_NORMAL), QUIET, RIGHT);
            canvas.write(name, RECT { left: room.left + edge * 2, right: number.left, ..line }, (letters, FW_NORMAL), INK, LEFT);
            self.spots.push((line, Act::Chapter(chapter)));
        }
        canvas.fill(RECT { left: room.right - 1, ..room }, DARK);
        let lane = self.lane_at(&RECT { right: end, bottom: room.bottom - edge, ..room });
        self.list = (most > 0).then_some(Slider { lane, at: self.listed, most });
        if let Some(list) = self.list {
            self.draw_slider(canvas, &list, Act::Roll);
        }
    }
}
