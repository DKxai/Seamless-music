#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
cargo build --release --locked
out="target/Seamless-Music-linux-x86_64.zip"
zip -q -j "$out" target/release/seamless-music distribution/package.json distribution/start.mjs distribution/START-HERE.txt
unzip -tq "$out"
