// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! No application is a Rust function: KMiri takes what the processes do from the
//! steps in its config.
#![no_std]

/// The board calls this before the kernel starts.
#[unsafe(no_mangle)]
fn kmiri_user_program() {}
