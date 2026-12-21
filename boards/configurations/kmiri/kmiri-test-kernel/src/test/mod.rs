// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! The kernel tests of `nrf52840dk-test-kernel` that need no hardware: they
//! use the software implementations in `capsules/extra`. The files are copies
//! of that board's.

pub(crate) mod hmac_sha256_test;
pub(crate) mod sha256_test;
pub(crate) mod siphash24_test;
