---
default: patch
---

# Let programs in termx use the microphone on macOS

Voice input in a program run in termx, such as Claude Code's "hold Space to
talk", could not record on macOS: it reported that there was no recording
device. macOS counts the microphone use of a program in a terminal as the
terminal's own, and termx did not declare that programs in it may ask for
the microphone, so macOS refused without asking. termx now declares it, and
the first time a program asks, macOS asks you whether termx may use the
microphone. termx itself records nothing.

After updating, quit termx and open it again, then start voice input: allow
termx when macOS asks. If you said no, turn termx on in System Settings ›
Privacy & Security › Microphone.
