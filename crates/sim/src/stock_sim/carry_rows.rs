//! The rows of an exact carry read, on several threads. Each column is a pure
//! read of the retained cuts, so the answer does not depend on the count of
//! threads: the rows come back in their order, and a refused read answers the
//! refusal of its first refused row, as one thread would.
//! Provenance: our own design; std scoped threads.

/// Threads started at the most.
const MOST_THREADS: usize = 8;
/// Pairs of a column and a cut for which a thread is worth its start.
const PAIRS_PER_THREAD: usize = 50_000;

/// One row of columns: their floors and their tops.
pub(super) type Row = (Vec<f64>, Vec<f64>);

#[cfg(test)]
thread_local! {
    /// The count of threads a test asks for (0: the machine's).
    pub(super) static THREADS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn threads(pairs: usize) -> usize {
    #[cfg(test)]
    {
        let set = THREADS.with(std::cell::Cell::get);
        if set > 0 {
            return set;
        }
    }
    // An error where there are no threads (the browser build): then none is started.
    let most = std::thread::available_parallelism().map_or(1, |n| n.get().min(MOST_THREADS));
    most.min(pairs / PAIRS_PER_THREAD).max(1)
}

/// `read` of each row `0..ny`, in order. `pairs`: the work of all rows.
pub(super) fn read_rows(ny: usize, pairs: usize, read: impl Fn(usize) -> Result<Row, String> + Sync) -> Result<Vec<Row>, String> {
    in_order(ny, pairs, read)
}

/// [`read_rows`] of rows that hold anything.
pub(super) fn in_order<R: Send>(ny: usize, pairs: usize, read: impl Fn(usize) -> Result<R, String> + Sync) -> Result<Vec<R>, String> {
    let n = threads(pairs).min(ny);
    if n < 2 {
        return (0..ny).map(read).collect();
    }
    let mut out: Vec<Option<Result<R, String>>> = (0..ny).map(|_| None).collect();
    let read = &read;
    std::thread::scope(|scope| {
        // Every `n`th row to one thread: the heavy rows stand side by side.
        let readers: Vec<_> = (0..n)
            .filter_map(|t| {
                let rows = move || {
                    let mut done = Vec::new();
                    for iy in (t..ny).step_by(n) {
                        let row = read(iy);
                        let refused = row.is_err();
                        done.push((iy, row));
                        if refused {
                            break;
                        }
                    }
                    done
                };
                std::thread::Builder::new().spawn_scoped(scope, rows).ok()
            })
            .collect();
        for (iy, row) in readers.into_iter().filter_map(|r| r.join().ok()).flatten() {
            out[iy] = Some(row);
        }
    });
    // A row that no thread read (no thread started, or it died) is read here.
    out.into_iter().enumerate().map(|(iy, row)| row.unwrap_or_else(|| read(iy))).collect()
}

#[cfg(test)]
#[path = "carry_rows_tests.rs"]
mod tests;
