// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! The machine's timer.

use core::cell::Cell;

use kernel::ErrorCode;
use kernel::hil::time::{Alarm, AlarmClient, Freq10MHz, Ticks, Ticks64, Time};
use kernel::utilities::cells::OptionalCell;
use kmiri::{interrupts, machine};

/// The machine tells the time in nanoseconds; a tick of [`Freq10MHz`] is 100.
const NS_PER_TICK: u64 = 100;

/// An [`Alarm`] on the machine's timer.
pub struct Timer<'a> {
    client: OptionalCell<&'a dyn AlarmClient>,
    /// When the alarm fires; the largest value if it is not armed.
    alarm: Cell<Ticks64>,
}

impl Timer<'_> {
    pub fn new() -> Self {
        Timer {
            client: OptionalCell::empty(),
            alarm: Cell::new(Ticks64::max_value()),
        }
    }

    /// The timer's interrupt came.
    pub fn handle_interrupt(&self) {
        self.set(Ticks64::max_value());
        self.client.map(|client| client.alarm());
    }

    fn set(&self, alarm: Ticks64) {
        self.alarm.set(alarm);
        interrupts::timer_set(alarm.into_u64().saturating_mul(NS_PER_TICK));
    }
}

impl Time for Timer<'_> {
    type Frequency = Freq10MHz;
    type Ticks = Ticks64;

    fn now(&self) -> Ticks64 {
        Ticks64::from(machine::time_now() / NS_PER_TICK)
    }
}

impl<'a> Alarm<'a> for Timer<'a> {
    fn set_alarm_client(&self, client: &'a dyn AlarmClient) {
        self.client.set(client);
    }

    fn set_alarm(&self, reference: Ticks64, dt: Ticks64) {
        let now = self.now();
        let expire = reference.wrapping_add(dt);
        // An alarm of the past fires at once.
        self.set(if now.within_range(reference, expire) {
            expire
        } else {
            now
        });
    }

    fn get_alarm(&self) -> Ticks64 {
        self.alarm.get()
    }

    fn disarm(&self) -> Result<(), ErrorCode> {
        self.set(Ticks64::max_value());
        Ok(())
    }

    fn is_armed(&self) -> bool {
        self.alarm.get() != Ticks64::max_value()
    }

    fn minimum_dt(&self) -> Ticks64 {
        Ticks64::from(1u64)
    }
}
