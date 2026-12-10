# =============================================================================
# filament-eval Makefile
# =============================================================================

CARGO ?= cargo
# A target with no `std`: building for it proves filament-checked pulls in nothing
# from `std` (FR-400-AC-9). `filament-eval` has no `std` feature at all (FR-401).
NO_STD_TARGET ?= thumbv7em-none-eabi

.PHONY: fmt fmt-check lint test test-construct-disabled build-no-std deny docs audit-unsafe size-ratchet ci clean

fmt:
	$(CARGO) fmt --all

fmt-check:
	$(CARGO) fmt --all -- --check

lint:
	$(CARGO) clippy --workspace --all-targets -- -D warnings
	$(CARGO) clippy --workspace --all-targets --all-features -- -D warnings
	$(CARGO) clippy -p filament-checked --lib --no-default-features --target $(NO_STD_TARGET) -- -D warnings
	$(CARGO) clippy -p filament-eval --lib --target $(NO_STD_TARGET) -- -D warnings

test:
	$(CARGO) test --workspace
	$(CARGO) test --workspace --all-features

# Function and file size ratchet, run by filament-spec-language's `arch-lint`
# binary: `make size-ratchet ARCH_LINT=/path/to/arch-lint`. The fingerprints pin
# the baseline; change them only when the baseline shrinks.
size-ratchet:
	@test -n "$(ARCH_LINT)" || { echo "size-ratchet: set ARCH_LINT to an arch-lint binary built from agent-ix/filament-spec-language at a33b4028104c0dc175f58a31ab7706cb2dd2c3fe (cargo build -p arch-lint)" >&2; exit 1; }
	"$(ARCH_LINT)" size-ratchet --root . --baseline spec/architecture/size-ratchet.baseline \
		--origin-fingerprint 14872292151586494069 --active-fingerprint 15007246566335977800

# FR-400-AC-4: with default features, checked-term constructors are unavailable.
test-construct-disabled:
	$(CARGO) test -j 4 -p filament-checked --doc -- --test-threads=4

build-no-std:
	$(CARGO) build -p filament-checked --no-default-features --target $(NO_STD_TARGET)
	$(CARGO) build -p filament-eval --target $(NO_STD_TARGET)

deny:
	$(CARGO) deny check

audit-unsafe:
	$(CARGO) run --locked -p unsafe-audit --manifest-path "$(CURDIR)/Cargo.toml" --

# cargo doc is a separate lint pass: rustdoc-only lints fire here, not in clippy.
docs:
	RUSTDOCFLAGS="-D warnings" $(CARGO) doc --workspace --no-deps --all-features

clean:
	$(CARGO) clean

ci: audit-unsafe fmt-check lint test size-ratchet test-construct-disabled build-no-std deny docs

# =============================================================================
# Documentation figures
# =============================================================================
# docs/images/figures.json defines the figures; ixd-figures (agent-ix/ix-diagrams) renders them.
# Install it with: cargo install --git https://github.com/agent-ix/ix-diagrams ix-diagrams

IXD ?= ixd

.PHONY: figures
figures:
	$(IXD) build docs/images/figures.json --out docs/images

.PHONY: figures-check
figures-check:
	$(IXD) build docs/images/figures.json --out docs/images --check
