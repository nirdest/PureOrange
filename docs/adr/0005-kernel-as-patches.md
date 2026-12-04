# 0005. Kernel changes live as patches on a pinned commit, not as a copied tree

- Status: accepted
- Date: 2026-12-05

## Context
The kernel will be optimized step by step, with source changes as well as config changes. Copying the vendor tree into this repo has three problems:
- It adds about 1.3 GB and tens of thousands of files.
- It breaks on case-insensitive macOS file systems, where names such as `xt_TCPMSS.c` and `xt_tcpmss.c` collide.
- It hides what we actually changed among vendor code.

## Decision
- `kernel/source.env` pins the upstream commit.
- `kernel/patches/NNNN-*.patch` hold our changes in `git format-patch` form, one logical change per patch, each with its reason and measurement.
- `build.sh` resets the tree to the pinned commit and applies all patches on every build.
- The working tree for editing is available via `tools/po shell`, in the container volume, which is case-sensitive.
- This is the model used by Buildroot, OpenWrt and Nix.

## Consequences
- The repo stays small. Every change is reviewable and can be sent upstream.
- Rebasing to a new kernel means re-applying a short patch list.
- To change the kernel, edit in the container and export the patch (see AGENTS.md).

## Evidence
- First patch `0001`: the debug UART runs without DMA. It removes PDMA from the kernel and fixes the garbled console seen in boots 3 and 4.
