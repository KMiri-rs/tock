// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

// busy: a libtock-c application that sets the alarm a second ahead, computes in
// user mode for longer than that, so that the alarm's interrupt arrives while
// it runs, then waits for the alarm's upcall and exits. The fixture busy.toml
// plays it as a user script.

#include <stdbool.h>
#include <stdio.h>

#include <libtock/tock.h>

static volatile bool fired = false;

static void alarm_fired(int now, int expiration, int unused, void* ud) {
  (void)now; (void)expiration; (void)unused; (void)ud;
  fired = true;
}

int main(void) {
  printf("Busy.\n");
  uint32_t now, freq;
  tock_command_return_u32_to_returncode(command(0, 2, 0, 0), &now);
  tock_command_return_u32_to_returncode(command(0, 1, 0, 0), &freq);
  subscribe(0, 0, alarm_fired, NULL);
  uint32_t expiration;
  tock_command_return_u32_to_returncode(command(0, 6, now, freq), &expiration);
  for (volatile uint32_t i = 0; i < 20000000; i++) {
  }
  yield_for(&fired);
  printf("Done.\n");
  tock_exit(0);
  return 0;
}
