# prometheus-alloc

A custom heap allocator built from scratch using a **free list** data structure — developed as a deep-dive into understanding how heap allocators work at a low level.

---

## Overview

`prometheus-alloc` is a learning-driven implementation of a heap memory allocator. The goal was to strip away the abstractions of standard allocators and build one by hand, gaining a thorough understanding of memory management concepts along the way.

---

## How It Works

### Free List Allocator

The allocator maintains a **linked list of free memory blocks**. When an allocation is requested:

1. The free list is traversed to find a suitable block (first-fit strategy).
2. If a matching block is found, it is split if necessary, and the remainder is returned to the free list.
3. If no suitable block exists, additional memory is requested from the system.

On deallocation, the freed block is inserted back into the free list and **coalesced** with adjacent free blocks to reduce fragmentation.

---

## Features

- Free list memory management
- Block splitting on allocation
- Block coalescing on deallocation to minimize fragmentation

---

## Project Goals

This project was built **purely to deepen my understanding** of how heap allocators function under the hood. Topics explored through building it include:

- Memory layout and alignment
- Fragmentation (internal vs. external) and mitigation strategies
- Trade-offs between allocator speed, memory overhead, and complexity
- Low-level pointer arithmetic and block metadata management
