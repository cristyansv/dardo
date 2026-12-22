//! The line of a drawing: `box 10 20 300 40 "Here" keep`, `arrow #3`, `erase @here`.

use freefall_text::text::is_space;

use super::look::id;
use super::{Drawing, Erase, Shape, words};
use crate::command::Verb;
use crate::grammar::{Grammar, No, Read, after_colon, element_number};
use crate::number::number;
use crate::place::{Area, Place, Point, Scale};
use crate::quotes::{CUT_OFF, is_quoted, quoted_end};

const MAX_STEP: i64 = 99;
const MAX_POINTS: usize = 48;
const MAX_MOVES: usize = 64;

impl Grammar<'_> {
    /// `is_capital`: the line may only talk, as "Label the field" does.
    pub(crate) fn drawn(&self, verb: &str, rest: &str, is_capital: bool) -> Read<Verb> {
        let rest = rest.trim_start_matches(is_gap);
        let drawn = match (verb, Shape::named(verb)) {
            ("clear", _) if rest.is_empty() => Ok(Verb::Clear),
            ("erase", _) => self.erase(rest).map(Verb::Erase),
            (_, Some(Shape::Answer)) => self.answer(after_colon(rest), is_capital).map(Verb::Draw),
            (_, Some(shape)) => self.drawing(shape, rest).map(Verb::Draw),
            _ => Err(No::Prose),
        };
        drawn.map_err(|no| if is_capital { No::Prose } else { no })
    }

    /// Models leave out its quotes: `answer It is in the File menu`.
    fn answer(&self, rest: &str, is_capital: bool) -> Read<Drawing> {
        match rest.is_empty() || is_capital || begins(rest) {
            true => self.drawing(Shape::Answer, rest),
            false => self.drawing(Shape::Answer, &format!("\"{}\"", rest.replace('"', "\\\""))),
        }
    }

    fn drawing(&self, mut shape: Shape, rest: &str) -> Read<Drawing> {
        if !begins(rest) {
            return Err(No::Prose);
        }
        let mut said = split(rest)?.into_iter().peekable();
        if let Shape::Step(step) = &mut shape {
            let number = said.next().and_then(number).ok_or(NEEDS_STEP)?;
            if !(1..=MAX_STEP).contains(&number) {
                return Err(format!("step number must be 1-{MAX_STEP}").into());
            }
            *step = number.unsigned_abs() as u8;
        }
        let element = said.peek().and_then(|word| element(word));
        let mut numbers = vec![];
        if element.is_some() {
            if matches!(
                shape,
                Shape::Line | Shape::Stroke | Shape::Pen | Shape::Marker | Shape::Text
            ) {
                return Err(format!("{} takes coordinates, not #N", shape.name()).into());
            }
            said.next();
        }
        while let Some(number) = said.peek().and_then(|word| number(word)).filter(|_| element.is_none()) {
            numbers.push(number);
            said.next();
        }
        let mut drawing = Drawing::new(shape, Place::Anywhere);
        if let Some(text) = said.next_if(|word| is_quoted(word)) {
            drawing.words = words::read(text, shape)?;
        }
        for word in said {
            drawing.dress(word)?;
        }
        if shape.needs_words() && drawing.words.is_empty() {
            return Err(needs(shape).into());
        }
        drawing.place = match element {
            Some(number) => Place::On(self.target(number)?),
            None => place(shape, &numbers, self.scale)?,
        };
        Ok(drawing)
    }

    /// `erase @id` or `erase X Y W H`.
    fn erase(&self, rest: &str) -> Read<Erase> {
        if !begins(rest) && !rest.starts_with('@') {
            return Err(No::Prose);
        }
        let said = split(rest)?;
        let numbers: Option<Vec<i64>> = said.iter().map(|word| number(word)).collect();
        match (said.as_slice(), numbers.as_deref()) {
            ([name], _) if name.starts_with('@') => Ok(Erase::Named(id(name)?)),
            (_, Some(&[x, y, w, h])) => Ok(Erase::In(area("erase", Area { x, y, w, h }, self.scale)?)),
            _ => Err("erase needs @id or X Y W H".into()),
        }
    }
}

/// It goes on as a drawing does: with a number, an element or its words in quotes.
fn begins(rest: &str) -> bool {
    let first = rest.split(is_gap).find(|word| !word.is_empty()).unwrap_or("");
    first.starts_with(['"', '\'']) || number(first).is_some() || element(first).is_some()
}

fn element(word: &str) -> Option<i64> {
    element_number(word)
        .filter(|(_, rest)| rest.is_empty())
        .map(|(number, _)| number)
}

fn is_gap(c: char) -> bool {
    is_space(c) || c == ','
}

/// The words of a line, a quoted text as one of them.
fn split(mut rest: &str) -> Result<Vec<&str>, &'static str> {
    let mut words = vec![];
    loop {
        rest = rest.trim_start_matches(is_gap);
        let end = match rest.chars().next() {
            None => return Ok(words),
            Some('"' | '\'') => quoted_end(rest).ok_or(CUT_OFF)?,
            Some(_) => rest
                .find(|c| is_gap(c) || matches!(c, '"' | '\''))
                .unwrap_or(rest.len()),
        };
        let (word, after) = rest.split_at(end);
        words.push(word);
        rest = after;
    }
}

/// `numbers`: all that the line has before its words.
fn place(shape: Shape, numbers: &[i64], scale: Scale) -> Result<Place, String> {
    let name = shape.name();
    let points = numbers.chunks_exact(2).map(|pair| (pair[0], pair[1]));
    let is_path = |most| numbers.len().is_multiple_of(2) && (2..=most).contains(&(numbers.len() / 2));
    match (shape, numbers) {
        (Shape::Answer, []) => Ok(Place::Anywhere),
        (Shape::Step(_) | Shape::Label | Shape::Text | Shape::Card | Shape::Answer, &[x, y]) => {
            Ok(Place::At(scale.pixel((x, y))?))
        }
        (Shape::Box | Shape::Highlight | Shape::Ellipse, &[x, y, w, h]) => {
            Ok(Place::In(area(name, Area { x, y, w, h }, scale)?))
        }
        (Shape::Circle, &[x, y, radius]) => {
            let (w, h) = scale.ends();
            let middle = scale.pixel((x, y))?;
            match radius {
                ..=0 => Err("circle needs a positive R".into()),
                _ if radius > w.max(h) => Err("circle R larger than the screenshot".into()),
                _ => Ok(Place::Around(middle, scale.radius(radius))),
            }
        }
        (Shape::Line | Shape::Arrow, &[x1, y1, x2, y2]) => {
            let (from, to) = (scale.pixel((x1, y1))?, scale.pixel((x2, y2))?);
            match from == to {
                true => Err(format!("{name} needs two different points")),
                false => Ok(Place::Between(from, to)),
            }
        }
        (Shape::Stroke, _) if is_path(MAX_POINTS) => along(name, points, scale),
        (Shape::Pen | Shape::Marker, _) if is_path(MAX_MOVES + 1) => {
            // The first pair is a place, and the others are ways to go from there.
            let places = points.scan((0, 0), |at, (dx, dy)| {
                *at = (at.0 + dx, at.1 + dy);
                Some(*at)
            });
            along(name, places, scale)
        }
        _ => Err(needs(shape)),
    }
}

fn along(name: &str, points: impl Iterator<Item = Point>, scale: Scale) -> Result<Place, String> {
    let points: Vec<Point> = points.map(|point| scale.pixel(point)).collect::<Result<_, _>>()?;
    match points.iter().all(|point| *point == points[0]) {
        true => Err(format!("{name} needs a path longer than one pixel")),
        false => Ok(Place::Along(points)),
    }
}

fn area(name: &str, area: Area, scale: Scale) -> Result<Area, String> {
    let Area { x, y, w, h } = area;
    let (right, bottom) = scale.ends();
    scale.pixel((x, y))?;
    if w <= 0 || h <= 0 {
        return Err(format!("{name} needs positive W H"));
    }
    if x + w > right || y + h > bottom {
        return Err(format!("{name} {x},{y} {w}x{h} runs outside screenshot"));
    }
    Ok(scale.area(area))
}

const NEEDS_STEP: &str = "step needs K X Y or K #N";

fn needs(shape: Shape) -> String {
    let what = match shape {
        Shape::Box | Shape::Highlight | Shape::Ellipse => "X Y W H or #N",
        Shape::Circle => "X Y R or #N",
        Shape::Line => "X1 Y1 X2 Y2",
        Shape::Arrow => "X1 Y1 X2 Y2 or #N",
        Shape::Stroke => "2-48 points: X1 Y1 X2 Y2 ...",
        Shape::Pen | Shape::Marker => "X Y then 1-64 moves DX DY",
        Shape::Step(_) => return NEEDS_STEP.into(),
        Shape::Label | Shape::Card => "X Y \"text\" or #N \"text\"",
        Shape::Text => "X Y \"text\"",
        Shape::Answer => "\"text\" (answer \"...\", answer #N \"...\", answer X Y \"...\")",
    };
    format!("{} needs {what}", shape.name())
}
