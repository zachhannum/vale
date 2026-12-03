#!/bin/sh
# Builds the background prototype of Isotherm, installs it on the connected
# iPad or iPhone, and starts it. You do not need to open Xcode.
#
# Usage: scripts/isotherm-bg-proto-ipad.sh
# Set DEVELOPMENT_TEAM to use a different Apple developer team.
exec "$(dirname "$0")/ipad-run.sh" isotherm-bg-proto IsothermBgProto dev.vale.isotherm-bg-proto "Isotherm BG"
