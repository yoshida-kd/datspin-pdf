#!/bin/bash
# try.sh PDF : the program on a virtual screen (Xvfb), the steps of src/test.rs on stdin
export VK_DRIVER_FILES=/nonexistent VK_ICD_FILENAMES=/nonexistent    # datspin-scan: the GPU of this machine is only used through its queue
R=$(cd "$(dirname "$0")/.." && pwd); mkdir -p "$R/work/native/config"; export DATSPIN_TEST="$(cat)" XDG_CONFIG_HOME=$R/work/native/config DATSPIN_PDFIUM=$R/third_party/pdfium/libpdfium.so; unset WAYLAND_DISPLAY
env -u DBUS_SESSION_BUS_ADDRESS timeout 300 xvfb-run -a -s "-screen 0 1500x1000x24" "$R/target/release/datspin-pdf" "$1" 2>&1
