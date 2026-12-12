# Architecture

Rewrite this file once decisions are locked in, or delete it until then.
It holds the locked-in decisions.
One sentence per line.

## The constraint

Which hardware primitive the core domain object becomes, and the cost model that follows.

## The partition

How the domain maps onto that primitive.

## Crate layout

One line per crate: its responsibility, the crates it depends on, and where the `no_std` barrier sits.

## Boundaries and invariants

What crosses each crate boundary, and what never does.
An invariant is often the absence of something.

## Tech stack

Each entry of `[workspace.dependencies]`, and the reason it is there.
