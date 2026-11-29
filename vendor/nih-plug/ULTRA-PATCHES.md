# Local NIH-plug integration

Source pinned to upstream revision `28b149ec4d62757d0b448809148a0c3ca6e09a95`.
Only source, the derive crate and license are included. Standalone tools, examples
and upstream workspace metadata are excluded. Runtime dependency revisions remain
locked by the Ultra project Cargo.lock.

Ultra patches:

- `Vst3Plugin::supports_sample_rate(f64)` allows an instrument to reject rates
  during `setupProcessing`, before component activation. Default: finite positive.
- VST3 setup validates the negotiated 32-bit sample format, positive maximum block
  size, representability as internal f32, and the plugin's supported sample rate.
  Failed negotiation returns false without replacing the accepted buffer config.
- Other controller/bypass integration changes are documented by the Ultra project.
- Editor preset recalls run on the GUI thread between processing blocks. This
  allows recall while the host has paused callbacks. Audio callbacks that overlap
  the recall return silence for that block. The host receives the completed state
  notification after the restore releases the processing lock. A fixed-size
  editor keeps its current size during recall.

`IAudioProcessor::setupProcessing` is the SDK's pre-activation format negotiation
entry point; `canProcessSampleSize` still advertises only 32-bit float processing.
