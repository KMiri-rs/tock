#!/usr/bin/env bash

# Licensed under the Apache License, Version 2.0 or the MIT License.
# SPDX-License-Identifier: Apache-2.0 OR MIT
# Copyright Tock Contributors 2026.

# Tock's QEMU CI tests of this board (`tools/ci/qemu-virt-ci-runner`,
# `boards/qemu_rv64_virt.rs`) under KMiri, each application played by its
# user script (`../../qemu_rv64_virt-kmiri/script`). A test passes when
# KMiri reports no undefined behavior, the kernel prints the CI's needles and,
# for the tests that draw, the screen has the CI's SHA-256. The system calls
# are also compared with those of the native run (NAME.native.log). See
# README.md.
#
# usage: ci/ci.sh [TEST ...]    (default: all those KMiri can run)
#
# Each test runs in directory TEST of the current directory. Environment:
# MIRIFLAGS_EXTRA (default -Zmiri-tree-borrows), as for script.sh.

set -uo pipefail

CI=$(cd "$(dirname "$0")" && pwd)
SCRIPT=$(cd "$CI/../../qemu_rv64_virt-kmiri/script" && pwd)
FIX=$SCRIPT/fixtures
export KMIRI_BOARD=$(cd "$CI/.." && pwd)
export MIRIFLAGS_EXTRA=${MIRIFLAGS_EXTRA--Zmiri-tree-borrows}
# The serial input is timed in ticks of the CLINT's mtime: 10 MHz.
MS=10000

# input AFTER DELAY_MS BYTES: what the CI types into the console, BYTES
# DELAY_MS after the kernel printed AFTER.
input() {
    printf '\n[[uart16550.input]]\nafter = "%s"\ndelay = %d\nbytes = "%s"\n' "$1" $(($2 * MS)) "$3"
}

# key AFTER DELAY_MS KEY: the key KEY (a QEMU key name) that the CI types on
# the VirtIO keyboard DELAY_MS after the kernel printed AFTER: two QMP
# `input-send-event` commands, the key going down and then up. The CI sends
# the second once QEMU has answered the first; here it comes 1 ms later.
key() {
    printf '\n[[virtio_keyboard.input]]\nafter = "%s"\ndelay = %d\nkey = "%s"\ndown = true\n' "$1" $(($2 * MS)) "$3"
    printf '\n[[virtio_keyboard.input]]\ndelay = %d\nkey = "%s"\ndown = false\n' $MS "$3"
}

# keyboard_machine: the board's machine with a VirtIO keyboard in the
# transport after the GPU's (0x10006000, PLIC source 6), where QEMU puts
# `-device virtio-keyboard-device` given after the RNG and the GPU. Only the
# test that types on it has it: the kernel's keyboard driver gives the event
# queue 3 entries, which KMiri reports (a split virtqueue has a power of 2),
# so with the keyboard every test stops while the kernel starts.
keyboard_machine() {
    sed '/^\[\[virtio_mmio_empty\]\]$/{N;/\nbase_addr = 0x10006000$/d;}' "$KMIRI_BOARD/kmiri.toml"
    printf '\n# A VirtIO keyboard, where QEMU puts it after the RNG and the GPU.\n'
    printf '[[virtio_keyboard]]\nbase_addr = 0x10006000\nirq = 6\n'
}

# in_order FILE NEEDLE...: the needles are in FILE, in this order.
in_order() {
    local rest
    rest=$(cat "$1")
    shift
    for needle; do
        case $rest in
            *"$needle"*) rest=${rest#*"$needle"} ;;
            *) echo "needle not found: $needle"; return 1 ;;
        esac
    done
}

# any_order FILE NEEDLE...
any_order() {
    local file=$1 needle
    shift
    for needle; do
        grep -qF -- "$needle" "$file" || { echo "needle not found: $needle"; return 1; }
    done
}

# run TEST APP SCRIPT INPUTS: plays SCRIPT with APP (empty: none) and INPUTS
# typed into the console or on the keyboard, in directory TEST; fails if KMiri
# reported undefined behavior or stopped at something it reports otherwise
# (as a driver doing what the device does not allow).
run() {
    mkdir -p "$1" && cd "$1" || return 1
    cp "$3" "$1.toml" && printf '%s' "$4" > "$1.input.toml"
    echo "== $1"
    KMIRI_EXTRA_TOML=$1.input.toml bash "$SCRIPT/script.sh" "$2" "$1.toml" "$CI/$1.native.log"
    if grep -q '^error: Undefined Behavior' "$1.kmiri.err"; then
        echo "FAIL $1: undefined behavior"
        return 1
    fi
    if grep -q '^error: unsupported operation' "$1.kmiri.err"; then
        echo "FAIL $1: $(grep -m1 '^error: unsupported operation' "$1.kmiri.err")"
        return 1
    fi
}

# run2 TEST APP1 SCRIPT1 APP2 SCRIPT2 INPUTS: as run, with two applications
# in flash as tockloader puts them: APP1 is linked for the start of the
# application flash and APP2 for 0x10000 on. The kernel starts each where its
# native trace shows its first `function_call`.
run2() {
    mkdir -p "$1" || return 1
    python3 "$SCRIPT/apps.py" "$1/$1.apps" "$2" "$4@0x10000" || return 1
    printf '[user]\nprogram = [\n    { file = "%s", entry = 0x801000a8 },\n    { file = "%s", entry = 0x801100a8 },\n]\n' \
        "$3" "$5" > "$1/$1.user.toml"
    run "$1" "$PWD/$1/$1.apps" "$PWD/$1/$1.user.toml" "$6"
}

# check TEST HASH: the run ended as it should, with the screen of HASH
# (empty: none checked). The needles are checked before.
check() {
    local out=$1.kmiri
    if ! grep -q '^error: all started CPUs are halted' "$out.err"; then
        echo "FAIL $1: the kernel did not end waiting for an interrupt"
        return 1
    fi
    if [ -n "$2" ] && [ "$(sha256sum < "$out.screen.ppm" | cut -d' ' -f1)" != "$2" ]; then
        echo "FAIL $1: the screen is not the expected one"
        return 1
    fi
    echo "PASS $1"
}

test_c_hello() {
    run c_hello "$FIX/c_hello.tbf" "$FIX/c_hello.toml" "" &&
        in_order c_hello.kmiri.out "Hello World!" && check c_hello ""
}

# The screen is taken 500 ms after "Entering main loop.": under KMiri, the
# screen once the processes have exited and the kernel waits.
test_led_odd() {
    run led-odd "$FIX/led-odd.tbf" "$CI/led-odd.toml" "" &&
        in_order led-odd.kmiri.out "Entering main loop." &&
        check led-odd c4d49a185592f23074ae5b83caa7d506967fbe8f93a547fa60de93bc2ddd282f
}

test_tock_logo() {
    run tock-logo "$CI/tock-logo.tbf" "$CI/tock-logo.toml" "" &&
        in_order tock-logo.kmiri.out "Entering main loop." &&
        check tock-logo 4150b38c3cf468a388c0a09eb309ac8c480f692599cc0fc3e2684e0fafb5463d
}

test_led_odd_logo() {
    run2 led-odd-logo "$FIX/led-odd.tbf" "$CI/led-odd.toml" \
        "$CI/tock-logo.0x80110080.tbf" "$CI/tock-logo.toml" "" &&
        in_order led-odd-logo.kmiri.out "Entering main loop." &&
        check led-odd-logo bfec0b5a3c5b72edb6128c7c9b6690b56d7ac93e1047d9ef45a22be0c9b4d4fa
}

test_console() {
    run console "$CI/console.tbf" "$CI/console.toml" \
        "$(input "Entering main loop." 30 a; input "Got character: 'a'" 100 R)" &&
        in_order console.kmiri.out "Entering main loop." "Got character: 'a'" "Got character: 'R'" &&
        check console ""
}

test_hello_pconsole() {
    run hello-pconsole "$FIX/c_hello.tbf" "$FIX/c_hello.toml" "$(input "" 100 '\n\r')" &&
        any_order hello-pconsole.kmiri.out "Hello World!" "tock$" && check hello-pconsole ""
}

test_pconsole_help() {
    run pconsole-help "" "$CI/pconsole-help.toml" "$(input "" 500 'help\n\r')" &&
        in_order pconsole-help.kmiri.out "Valid commands are: help status list stop start fault boot terminate process kernel reset panic console-start console-stop" &&
        check pconsole-help ""
}

# `blink` never exits: its script ends waiting after a second of blinking
# (blink.toml), and the native run was stopped later. The CI's needles are
# looked for in the process console's list, as the kernel's loading messages
# also name the processes.
test_pconsole_list() {
    NATIVE_LONGER=1 run2 pconsole-list "$FIX/c_hello.tbf" "$FIX/c_hello.toml" \
        "$CI/blink.0x80110080.tbf" "$CI/blink.toml" "$(input "" 500 'list\n\r')" &&
        sed -n '/ PID  *ShortID  *Name/,$p' pconsole-list.kmiri.out > pconsole-list.list &&
        any_order pconsole-list.list "blink" "c_hello" && check pconsole-list ""
}

test_exit() {
    run exit "$FIX/exit.tbf" "$FIX/exit.toml" "$(input "Exiting." 500 'list\n\r')" &&
        in_order exit.kmiri.out "Testing exit." "Exiting." &&
        in_order exit.kmiri.out "exit" "Terminated" && check exit ""
}

test_unexpected_rx() {
    run unexpected-rx "$FIX/c_hello.tbf" "$FIX/c_hello.toml" "$(input "" 0 a)" &&
        in_order unexpected-rx.kmiri.out "Hello World!" && check unexpected-rx ""
}

test_syscall_return() {
    run syscall-return "$CI/syscall-return.tbf" "$CI/syscall-return.toml" "" &&
        in_order syscall-return.kmiri.out "All tests succeeded" && check syscall-return ""
}

# The keyboard is the CI's up arrow, which the board makes button 0.
test_button_print() {
    mkdir -p button_print && keyboard_machine > button_print/machine.toml &&
        KMIRI_MACHINE=$PWD/button_print/machine.toml run button_print "$CI/button_print.tbf" \
            "$CI/button_print.toml" "$(key "[TEST] Button Press" 100 up)" &&
        in_order button_print.kmiri.out "[TEST] Button Press" "Button Press! Button: 0 Status: 0" &&
        check button_print ""
}

TESTS=(c_hello led-odd tock-logo led-odd-logo console hello-pconsole pconsole-help pconsole-list exit unexpected-rx
    syscall-return button_print)
[ $# -gt 0 ] && TESTS=("$@")
failed=0
for t in "${TESTS[@]}"; do
    ( "test_${t//-/_}" ) || failed=$((failed + 1))
done
echo "$((${#TESTS[@]} - failed)) of ${#TESTS[@]} passed"
[ $failed -eq 0 ]
