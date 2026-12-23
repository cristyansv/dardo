//! What the user asked for lately and what came of it, for as long as the app
//! runs. The brain tells it, and nothing of it is written here: only a record is
//! on the disk, and they say whether there is one.

use std::io;
use std::sync::Arc;

use freefall_data::Record;
use freefall_protocol::brain::{End, Order};

/// Nobody looks through more of them.
const KEPT: usize = 200;

/// From the one that they said last. Whoever shows them has the list as it was
/// when they looked.
#[derive(Debug, Clone, Default)]
pub struct Orders(Arc<Vec<Order>>);

impl Orders {
    /// The last ones of a record.
    pub fn of(record: &Record) -> io::Result<Orders> {
        let last = record.all()?.into_iter().rev().map(Order::from);
        let mut orders = Orders::default();
        last.filter(is_shown).take(KEPT).for_each(|order| orders.add(order));
        Ok(orders)
    }

    pub fn all(&self) -> Arc<Vec<Order>> {
        self.0.clone()
    }

    /// One more is over. What they said after it can be over already.
    pub fn add(&mut self, order: Order) {
        // The record may have it, too.
        if !is_shown(&order) || self.0.contains(&order) {
            return;
        }
        let orders = Arc::make_mut(&mut self.0);
        let place = orders.partition_point(|other| other.at > order.at);
        orders.insert(place, order);
        orders.truncate(KEPT);
    }

    pub fn join(&mut self, others: Orders) {
        others.0.iter().for_each(|order| self.add(order.clone()));
    }
}

/// Whether something was done or said for it, or should have been. What was for
/// somebody else in the room is none of theirs. And what they went on from
/// before anything was done is in the next one, in the words of both.
fn is_shown(order: &Order) -> bool {
    let did_something = !order.did.is_empty();
    match order.ended {
        End::Silent => false,
        End::WentOn => did_something,
        End::Failed => true,
        _ => did_something || !order.said.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use freefall_data::{Did, Entry, Moment, Times};
    use freefall_protocol::brain::{By, OrderLine};

    use super::*;

    fn order(at: f64, said: &str, ended: End) -> Order {
        Order {
            at,
            said: said.into(),
            by: By::Voice,
            app: None,
            did: vec![],
            ended,
            why: None,
            took_ms: 900,
        }
    }

    fn with_a_line(order: Order) -> Order {
        let line = OrderLine {
            line: "press tab".into(),
            on: None,
            how: "ok".into(),
            after_ms: 400,
        };
        Order {
            did: vec![line],
            ..order
        }
    }

    fn all(orders: impl IntoIterator<Item = Order>) -> Orders {
        let mut all = Orders::default();
        orders.into_iter().for_each(|order| all.add(order));
        all
    }

    fn said(orders: &Orders) -> Vec<&str> {
        orders.0.iter().map(|order| &*order.said).collect()
    }

    #[test]
    fn they_are_there_as_they_were_said() {
        let orders = all([
            order(2.0, "next tab", End::Done),
            order(3.0, "scroll down", End::Done),
            order(1.0, "send Ana the report", End::ByEsc),
        ]);
        assert_eq!(said(&orders), ["scroll down", "next tab", "send Ana the report"]);
    }

    #[test]
    fn what_was_for_somebody_else_is_none_and_what_went_on_is_in_the_next_one() {
        for (said, ended, without, with) in [
            ("and then she said", End::Silent, false, false),
            ("open Notes", End::WentOn, false, true),
            ("open Notes", End::Done, true, true),
            ("open Notes", End::Asked, true, true),
            ("open Notes", End::ByVoice, true, true),
            // Nobody knows what they said.
            ("", End::Failed, true, true),
            ("", End::ByEsc, false, true),
            ("", End::Done, false, true),
        ] {
            let is_there = |order: Order| !all([order]).0.is_empty();
            let order = order(1.0, said, ended);
            assert_eq!(
                (is_there(order.clone()), is_there(with_a_line(order))),
                (without, with),
                "{said:?} {ended:?}"
            );
        }
    }

    /// It goes on by itself with what had to wait for something else.
    #[test]
    fn what_it_took_up_again_is_there_with_what_came_of_it() {
        let went_on = order(1.0, "check the box", End::WentOn);
        let again = with_a_line(Order {
            by: By::Again,
            ..order(3.0, "check the box", End::Done)
        });
        let orders = all([went_on, order(2.0, "next tab", End::Done), again]);
        assert_eq!(said(&orders), ["check the box", "next tab"]);
    }

    #[test]
    fn the_oldest_make_room() {
        let many = |n: usize| order(n as f64, &n.to_string(), End::Done);
        let mut orders = all((0..250).map(many));
        assert_eq!(
            (orders.0.len(), said(&orders)[0], said(&orders)[199]),
            (200, "249", "50")
        );
        orders.add(many(3));
        assert_eq!((orders.0.len(), said(&orders)[199]), (200, "50"));
    }

    #[tokio::test(flavor = "local")]
    async fn what_a_record_has_is_there_once() {
        let home = tempfile::tempdir().unwrap();
        let record = Record::in_folder(home.path());
        assert!(Orders::of(&record).unwrap().0.is_empty(), "there is none yet");
        record.keep(true);
        let entry = |at: &str, said: &str, ended: End| Entry {
            at: at.parse::<Moment>().unwrap(),
            said: said.into(),
            by: By::Typed,
            app: Some("Mail".into()),
            did: vec![Did::ran("type \"hunter2\"", None, 700)],
            ended,
            why: None,
            ms: Times::default(),
            talk_ms: None,
            changed: None,
        };
        let last = entry("2099-12-23T10:00:07.123+01:00", "next tab", End::Done);
        for entry in [
            entry("2099-12-23T10:00:09.000+01:00", "scroll down", End::Done),
            // It took longer than what they said after it.
            entry("2099-12-23T10:00:01.000+01:00", "tidy up", End::Failed),
            entry("2099-12-23T10:00:03.000+01:00", "and then she said", End::Silent),
            last.clone(),
        ] {
            record.add(entry);
        }
        // The brain tells of it while somebody reads the record.
        let mut orders = all([Order::from(last)]);
        orders.join(Orders::of(&record).unwrap());
        assert_eq!(said(&orders), ["scroll down", "next tab", "tidy up"]);
    }
}
