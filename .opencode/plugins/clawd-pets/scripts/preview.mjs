#!/usr/bin/env node
import { pets } from "../src/pets.ts"

const allFrames = process.argv.includes("--all-frames")
const requested = process.argv.slice(2).filter((argument) => !argument.startsWith("--"))
const names = requested.length ? requested : Object.keys(pets)

function ansi(run) {
  const codes = []
  for (const [index, prefix] of [[1, 38], [2, 48]]) {
    if (!run[index]) continue
    const [r, g, b] = run[index].match(/[\da-f]{2}/gi).map((hex) => Number.parseInt(hex, 16))
    codes.push(`\u001b[${prefix};2;${r};${g};${b}m`)
  }
  return `${codes.join("")}${run[0]}\u001b[0m`
}

for (const name of names) {
  const sprite = pets[name]
  if (!sprite) {
    console.error(`Unknown pet: ${name}`)
    process.exitCode = 1
    continue
  }
  console.log(`\n${name} (${sprite.width}x${sprite.height})`)
  for (const [index, frame] of sprite.frames.entries()) {
    if (!allFrames && index > 0) break
    if (allFrames) console.log(`frame ${index + 1}`)
    console.log(frame.map((line) => line.map(ansi).join("")).join("\n"))
  }
}
