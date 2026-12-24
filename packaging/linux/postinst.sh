#!/bin/sh
# deb and rpm, after install: applies 70-voiceflow-uinput.rules now, so paste works without a restart.
# Never fails the install: a container has no udev, and after a restart the rule applies by itself.
if command -v udevadm >/dev/null 2>&1; then
  modprobe uinput 2>/dev/null || true
  udevadm control --reload 2>/dev/null || true
  udevadm trigger --name-match=uinput 2>/dev/null || true
fi
exit 0
