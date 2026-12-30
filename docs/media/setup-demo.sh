#!/bin/sh
# Make the sample projects that the demo clips use. Usage: setup-demo.sh DIR
# The projects have a fake author, so no real name is in the media.
set -eu
dir=${1:?usage: setup-demo.sh DIR}
rm -rf "$dir"
mkdir -p "$dir"
cd "$dir"

commit() { # commit "message" "date"
  GIT_AUTHOR_NAME="Ada Lovelace" GIT_AUTHOR_EMAIL="ada@example.com" GIT_AUTHOR_DATE="$2" \
  GIT_COMMITTER_NAME="Ada Lovelace" GIT_COMMITTER_EMAIL="ada@example.com" GIT_COMMITTER_DATE="$2" \
  git -c commit.gpgsign=false commit -q -m "$1"
}

# ---------------------------------------------------------------- Rust
mkdir -p tideline/src && cd tideline
git init -q -b main
cat > Cargo.toml <<'T'
[package]
name = "tideline"
version = "0.2.0"
edition = "2021"

[dependencies]
T
cat > src/tides.rs <<'T'
//! Tide heights from a simple harmonic model.

use std::f64::consts::PI;

/// One tidal constituent: an amplitude in metres and a period in hours.
pub struct Constituent {
    pub name: &'static str,
    pub amplitude: f64,
    pub period_hours: f64,
}

pub const M2: Constituent = Constituent { name: "M2", amplitude: 1.2, period_hours: 12.42 };
pub const S2: Constituent = Constituent { name: "S2", amplitude: 0.4, period_hours: 12.0 };
pub const K1: Constituent = Constituent { name: "K1", amplitude: 0.3, period_hours: 23.93 };

/// The height of the water at `hour`, in metres above the mean level.
pub fn height(parts: &[Constituent], hour: f64) -> f64 {
    parts.iter().map(|c| c.amplitude * (2.0 * PI * hour / c.period_hours).cos()).sum()
}
T
cat > src/main.rs <<'T'
mod tides;

use tides::{height, K1, M2, S2};

fn main() {
    let parts = [M2, S2, K1];
    println!("hour  height");
    for hour in 0..24 {
        let h = height(&parts, hour as f64);
        println!("{hour:>4}  {h:>6.2} m");
    }
}
T
printf 'target\n' > .gitignore
git add -A && commit "feat: tide heights from three constituents" "2026-11-03T10:00:00"
cat >> src/tides.rs <<'T'

/// The hour of the next high water after `from`, searched in steps of six minutes.
pub fn next_high(parts: &[Constituent], from: f64) -> f64 {
    let mut best = from;
    let mut top = f64::MIN;
    let mut t = from;
    while t < from + 13.0 {
        let h = height(parts, t);
        if h > top {
            top = h;
            best = t;
        }
        t += 0.1;
    }
    best
}
T
git add -A && commit "feat: find the next high water" "2026-11-17T14:30:00"
cat > src/main.rs <<'T'
mod tides;

use tides::{height, next_high, K1, M2, S2};

// The table prints one row for every hour of the day. The heights come from a harmonic model with three constituents (M2, S2 and K1), so they are only a rough guide and must not be used for navigation.
fn main() {
    let parts = [M2, S2, K1];
    println!("hour  height");
    for hour in 0..24 {
        let h = height(&parts, hour as f64);
        println!("{hour:>4}  {h:>6.2} m");
    }
    println!("next high water at hour {:.1}", next_high(&parts, 0.0));
}
T
git add -A && commit "feat: print the next high water" "2026-12-02T09:15:00"
# Work that is not committed yet: it shows the marks in the gutter.
python3 - <<'P'
import re
s = open("src/main.rs").read()
s = s.replace('println!("hour  height");', 'println!("hour  height (m)");')
s = s.replace('    println!("next high', '    let unused = 42;\n    println!("next high')
open("src/main.rs", "w").write(s)
P
cd ..

# ---------------------------------------------------------------- Go
mkdir -p ledger && cd ledger
git init -q -b main
cat > go.mod <<'T'
module example.com/ledger

go 1.22
T
cat > ledger.go <<'T'
package main

import (
	"fmt"
	"sort"
)

type Entry struct {
	Account string
	Cents int64
}

func total(entries []Entry) int64 {
	var sum int64
	for _, e := range entries {
		sum += e.Cents
	}
	return sum
}

func byAccount(entries []Entry) map[string]int64 {
	out := map[string]int64{}
	for _, e := range entries {
		out[e.Account] += e.Cents
	}
	return out
}

func main() {
  entries := []Entry{{"rent", -90000}, {"salary", 250000}, {"food", -32050}, {"food", -4120}}
  fmt.Printf("total: %d cents\n", total(entries))
  sums := byAccount(entries)
  names := make([]string, 0, len(sums))
  for name := range sums {
    names = append(names, name)
  }
  sort.Strings(names)
  for _, name := range names {
    fmt.Printf("%-8s %8d\n", name, sums[name])
  }
}
T
git add -A && commit "feat: sum a ledger by account" "2026-10-21T16:45:00"
cd ..

# ---------------------------------------------------------------- Web
mkdir -p notes-site/src/pages notes-site/src/components && cd notes-site
git init -q -b main
cat > package.json <<'T'
{
  "name": "notes-site",
  "version": "1.0.0",
  "scripts": { "dev": "astro dev", "build": "astro build" }
}
T
cat > src/components/Card.astro <<'T'
---
interface Props {
  title: string;
  href: string;
}
const { title, href } = Astro.props;
---

<a class="card" href={href}>
  <h2>{title}</h2>
  <slot />
</a>

<style>
  .card {
    display: block;
    padding: 1rem 1.25rem;
    border: 1px solid #d0d7de;
    border-radius: 8px;
    color: inherit;
    text-decoration: none;
  }
  .card:hover {
    border-color: #3b82f6;
  }
</style>
T
cat > src/pages/index.astro <<'T'
---
import Card from "../components/Card.astro";

const notes = [
  { title: "Tides", href: "/tides", text: "How the model of the sea works." },
  { title: "Ledgers", href: "/ledgers", text: "Money in, money out." },
];
---

<html lang="en">
  <body>
    <h1>My notes</h1>
    {notes.map((n) => (
      <Card title={n.title} href={n.href}>
        <p>{n.text}</p>
      </Card>
    ))}
  </body>
</html>
T
cat > README.md <<'T'
# notes-site

A small site of notes, made with Astro.

## Run

    npm install
    npm run dev
T
git add -A && commit "feat: a page with two cards" "2026-11-25T11:00:00"
cd ..
echo "Demo projects are in $dir"
