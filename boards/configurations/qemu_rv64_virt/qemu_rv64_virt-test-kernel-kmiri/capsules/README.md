KMiri Test Capsules
===================

Capsules used by `qemu_rv64_virt-test-kernel-kmiri`. Like every capsule they
are untrusted: the crate forbids `unsafe` code and uses only the kernel's
public interfaces. Each test case comes with a control that uses the same
interface as intended.
