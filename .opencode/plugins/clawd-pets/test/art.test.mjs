import assert from "node:assert/strict"
import { test } from "node:test"
import { activityPets, petNames, pets } from "../src/pets.ts"
import { pixelsToFrame } from "../scripts/convert.mjs"

const glyphs = new Set([" ", "▀", "▄", "█"])

test("all requested pets and activity groups are present", () => {
  assert.deepEqual([...petNames], [
    "happy", "bored", "thinking", "wizard", "debugger", "coding", "typing",
    "celebrating", "cool", "angry", "crying", "dizzy",
  ])
  for (const names of Object.values(activityPets)) {
    for (const name of names) assert.ok(petNames.includes(name))
  }
})

test("sprites fit 12x5 cells and retain valid colored half-blocks", () => {
  for (const [name, sprite] of Object.entries(pets)) {
    assert.equal(sprite.width, 12, name)
    assert.equal(sprite.height, 5, name)
    assert.equal(sprite.frames.length, 8, name)
    assert.ok(new Set(sprite.frames.map((frame) => JSON.stringify(frame))).size > 1, `${name} is animated`)
    for (const frame of sprite.frames) {
      assert.equal(frame.length, 5, name)
      for (const line of frame) {
        const text = line.map((run) => run[0]).join("")
        assert.equal([...text].length, 12, name)
        assert.ok([...text].every((glyph) => glyphs.has(glyph)), `${name}: invalid glyph`)
        for (const run of line) {
          if (run[1]) assert.match(run[1], /^#[\dA-F]{6}$/)
          if (run[2]) assert.match(run[2], /^#[\dA-F]{6}$/)
        }
      }
    }
  }
})

test("the base mascot keeps a solid Claude-like silhouette", () => {
  const frame = pets.happy.frames[0]
  const text = frame.map((line) => line.map((run) => run[0]).join(""))
  assert.deepEqual(text, [
    "  ████████  ",
    "████████████",
    "  ████████  ",
    "  █ █  █ █  ",
    "            ",
  ])
  for (const line of frame.slice(0, 4)) {
    for (const run of line) {
      assert.ok(!/[▀▄]/.test(run[0]), "base pixels must meet on integer boundaries")
      assert.equal(run[2], undefined, "no accidental dark background stripes")
    }
  }
  const eyes = frame[1].flatMap((run) => [...run[0]].map((glyph) => [glyph, run[1]]))
  assert.deepEqual(eyes[3], ["█", "#000000"])
  assert.deepEqual(eyes[8], ["█", "#000000"])
})

test("half-block conversion preserves top and bottom pixel colors", () => {
  const frame = pixelsToFrame([
    ["#112233", "#445566", undefined, "#AAAAAA"],
    ["#112233", "#778899", "#BBBBBB", undefined],
  ])
  assert.deepEqual(frame[0], [
    ["█", "#112233"],
    ["▀", "#445566", "#778899"],
    ["▄", "#BBBBBB"],
    ["▀", "#AAAAAA"],
  ])
})
