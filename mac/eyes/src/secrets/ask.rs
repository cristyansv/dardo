//! Questions to an element whose silence matters: a password field that does
//! not answer must not look like something harmless.

use std::array;

use freefall_system::{Answer, Attribute, Facts, Handle, Rect, Unanswered};

pub(crate) const WEB_AREA: &str = "AXWebArea";

/// Several attributes in one message.
pub(super) fn ask<const N: usize>(element: &Handle, names: [&str; N]) -> [Answer<Attribute>; N] {
    let answers = element.ask(&names);
    answers
        .try_into()
        .unwrap_or_else(|_| array::from_fn(|_| Err(Unanswered::Failed)))
}

/// Role and subrole. Nothing else is in these facts.
pub(super) fn kind(role: Answer<Attribute>, subrole: Answer<Attribute>) -> Result<Facts, Unanswered> {
    let word = |answer: Answer<Attribute>| match answer? {
        Some(Attribute::Text(word)) => Ok(word),
        None => Ok(String::new()),
        Some(_) => Err(Unanswered::Failed),
    };
    Ok(Facts {
        role: word(role)?,
        subrole: word(subrole)?,
        ..Facts::default()
    })
}

pub(super) fn element(answer: Answer<Attribute>) -> Answer<Handle> {
    match answer? {
        Some(Attribute::Element(element)) => Ok(Some(element)),
        None => Ok(None),
        Some(_) => Err(Unanswered::Failed),
    }
}

pub(super) fn elements(answer: Answer<Attribute>) -> Answer<Vec<Handle>> {
    match answer? {
        Some(Attribute::Elements(elements)) => Ok(Some(elements)),
        None => Ok(None),
        Some(_) => Err(Unanswered::Failed),
    }
}

/// `Ok(None)` also when it is nowhere, or of no size.
pub(super) fn area(position: Answer<Attribute>, size: Answer<Attribute>) -> Answer<Rect> {
    let area = match (position?, size?) {
        (Some(Attribute::Point(at)), Some(Attribute::Size(w, h))) => Rect::new(at.x, at.y, w, h),
        (None, _) | (_, None) => return Ok(None),
        _ => return Err(Unanswered::Failed),
    };
    Ok(crate::pixels::is_somewhere(&area).then_some(area))
}
