// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

//! Bounds on how much data a package may decode to, so that a small but highly
//! compressible package cannot exhaust memory or disk before its contents are
//! validated.

use std::io;
use std::io::Read;
use std::io::Write;

use crate::import_export::ImportError;
use crate::prelude::*;

const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;

#[derive(Clone, Copy, Debug)]
pub(super) struct DecodeLimits {
    /// Maximum decoded size of the `meta` member, which is read into memory.
    /// Its real content is a couple of bytes.
    pub(super) meta: u64,
    /// Maximum decoded size of the media list, which is read into memory.
    pub(super) media_list: u64,
    /// The collection and all media files together may decode to at most
    /// `max(budget_floor, budget_ratio * package size)`. The ratio matches
    /// what plain ZIP deflate can reach, and is far above what real
    /// collections and media compress to.
    pub(super) budget_floor: u64,
    pub(super) budget_ratio: u64,
}

impl DecodeLimits {
    pub(super) const DEFAULT: Self = Self {
        meta: 64 * KIB,
        media_list: 128 * MIB,
        budget_floor: 256 * MIB,
        budget_ratio: 1000,
    };

    pub(super) fn current() -> Self {
        #[cfg(test)]
        {
            TEST_LIMITS.with(|limits| limits.get())
        }
        #[cfg(not(test))]
        {
            Self::DEFAULT
        }
    }
}

#[cfg(test)]
thread_local! {
    static TEST_LIMITS: std::cell::Cell<DecodeLimits> =
        const { std::cell::Cell::new(DecodeLimits::DEFAULT) };
}

/// Runs `func` with `limits` in effect on the current thread.
#[cfg(test)]
pub(super) fn with_test_limits<T>(limits: DecodeLimits, func: impl FnOnce() -> T) -> T {
    let previous = TEST_LIMITS.with(|current| current.replace(limits));
    let result = func();
    TEST_LIMITS.with(|current| current.set(previous));
    result
}

/// Tracks how many more bytes the collection and media files of a package may
/// decode to.
#[derive(Debug)]
pub(super) struct DecodeBudget {
    remaining: u64,
}

impl DecodeBudget {
    pub(super) fn for_package_len(package_len: u64) -> Self {
        let limits = DecodeLimits::current();
        Self {
            remaining: limits
                .budget_floor
                .max(package_len.saturating_mul(limits.budget_ratio)),
        }
    }

    /// Fails early if the sizes a package declares for its members already
    /// exceed the budget, so nothing has to be decoded to reject it.
    pub(super) fn ensure_declared_fits(&self, declared_total: u64) -> Result<()> {
        if declared_total > self.remaining {
            Err(too_large())
        } else {
            Ok(())
        }
    }

    /// The most bytes the next member may decode to: its declared size if
    /// known, but never more than what is left of the budget.
    pub(super) fn limit_for(&self, declared: Option<u64>) -> u64 {
        declared.map_or(self.remaining, |declared| declared.min(self.remaining))
    }

    pub(super) fn consume(&mut self, bytes: u64) {
        self.remaining = self.remaining.saturating_sub(bytes);
    }
}

pub(super) fn too_large() -> AnkiError {
    AnkiError::ImportError {
        source: ImportError::TooLarge,
    }
}

/// Copies `reader` to `writer`, zstd-decoding it first if `zstd` is set, and
/// writing at most `limit` bytes. Returns the number of bytes written, or
/// `None` if the data does not fit in `limit`.
pub(super) fn copy_limited(
    reader: impl Read,
    writer: &mut impl Write,
    zstd: bool,
    limit: u64,
) -> io::Result<Option<u64>> {
    if zstd {
        copy_plain_limited(zstd::stream::read::Decoder::new(reader)?, writer, limit)
    } else {
        copy_plain_limited(reader, writer, limit)
    }
}

fn copy_plain_limited(
    mut reader: impl Read,
    writer: &mut impl Write,
    limit: u64,
) -> io::Result<Option<u64>> {
    let written = io::copy(&mut (&mut reader).take(limit), writer)?;
    if written == limit && has_more(&mut reader)? {
        Ok(None)
    } else {
        Ok(Some(written))
    }
}

/// True if `reader` would yield at least one more byte.
pub(super) fn has_more(reader: &mut impl Read) -> io::Result<bool> {
    let mut byte = [0u8];
    loop {
        match reader.read(&mut byte) {
            Ok(count) => return Ok(count > 0),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
}

#[cfg(test)]
mod tests;
