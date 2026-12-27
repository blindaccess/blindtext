# First speech after an automatic restart

Debian VM 201 ran one release restart with Insert and one with Caps
Lock. The test used four vCPUs, a CPU limit of two and affinity
`0-7`. The old reader was silent when it received SIGKILL. The new
reader first announced the focused GTK4 checkbox, including its window
name. It then handled the modifier shortcuts and stopped cleanly.

The first sustained audio on the PipeWire null sink started 189.131
to 190.392 ms after the Insert fault and 184.313 to 185.635 ms after
the Caps Lock fault. The lower bound starts when the pidfd reported
exit. The upper bound starts just before delivering the signal.
The guest returned to eight vCPUs and a zero CPU limit.

Method
Timing samples
Insert speech
Caps Lock speech
Restored VM configuration
Debian gate
Source manifest
