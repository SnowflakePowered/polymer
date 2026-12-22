#!/bin/sh
set -e
setcap cap_net_admin+ep /usr/lib/polymer/polymer-gui || echo "polymer: setcap failed; Bluetooth adapters will be unavailable" >&2
