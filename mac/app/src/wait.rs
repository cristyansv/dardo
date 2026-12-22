//! Waiting for whatever comes first.

use std::future::{pending, ready};

use futures_util::future::{LocalBoxFuture, select_all};

/// The first in the list wins when more than one is there.
pub async fn first_of<T>(all: impl IntoIterator<Item = LocalBoxFuture<'_, T>>) -> T {
    select_all(all).await.0
}

/// For good when there is nothing to wait for.
pub async fn there<T>(what: Option<impl Future<Output = T>>) -> T {
    match what {
        Some(what) => what.await,
        None => pending().await,
    }
}

/// The same when there is nothing left: `None` is the end.
pub async fn next_of<T>(next: impl Future<Output = Option<T>>) -> T {
    there(next.await.map(ready)).await
}

#[cfg(test)]
mod tests {
    use std::future::ready;

    use futures_util::FutureExt;

    use super::*;
    use crate::testing::is_waiting;

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn what_never_comes_does_not_stop_the_rest() {
        let all = [
            there::<i32>(None::<std::future::Ready<i32>>).boxed_local(),
            next_of(ready(None)).boxed_local(),
            next_of(ready(Some(1))).boxed_local(),
            there(Some(ready(2))).boxed_local(),
        ];
        assert_eq!(first_of(all).await, 1);
        assert!(is_waiting(next_of(ready(None::<i32>))).await);
    }
}
