#!/bin/bash
for _ in $(seq "$N"); do timeout 60 "$LOADER" "$EXE" "$FILE"; done
