# MADAR Deputy

Architecture references: ARCH-049 through ARCH-056. This directory is reserved for the persistent Rust deputy. Initial scaffold only; no training or persistent memory is implemented yet.

Planned modules: identity, learning, memory, capabilities, evaluation, teacher gateway, and error diagnosis. Learning must use authorized teachers and validated KB evidence; model replacement must not erase deputy identity. Weight updates require offline validation and approval. Django provides administration and presentation only.
