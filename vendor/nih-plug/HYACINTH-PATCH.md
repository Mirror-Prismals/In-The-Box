Vendored from nih-plug revision 28b149ec4d62757d0b448809148a0c3ca6e09a95.
Local change: VST3 set_bus_arrangements accepts null input/output arrays when their bus count is zero, while still rejecting null arrays for positive counts. Required for Hyacinth's no-audio-input instrument configuration.
