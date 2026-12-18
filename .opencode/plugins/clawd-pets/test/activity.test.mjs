import assert from "node:assert/strict"
import { test } from "node:test"
import { errorPet, isPetName, nextPet, parsePet, petForTool } from "../src/activity.ts"
import { petNames } from "../src/pets.ts"

test("manual names, aliases and cycling", () => {
  assert.equal(parsePet("clawd-working-wizard"), "wizard")
  assert.equal(parsePet("idle"), "happy")
  assert.equal(parsePet("success"), "celebrating")
  assert.equal(parsePet("unknown"), undefined)
  assert.ok(isPetName("crying"))
  assert.equal(nextPet("happy"), "bored")
  assert.equal(nextPet(petNames.at(-1)), petNames[0])
})

test("file edits use coding and other tools use working pets", () => {
  assert.equal(petForTool("edit"), "coding")
  assert.equal(petForTool("write"), "coding")
  assert.equal(petForTool("apply_patch"), "coding")
  assert.equal(petForTool("bash"), "debugger")
  assert.equal(petForTool("websearch"), "wizard")
})

test("errors rotate through all error pets", () => {
  assert.deepEqual([errorPet(0), errorPet(1), errorPet(2)], ["angry", "crying", "dizzy"])
  assert.equal(errorPet(-1), "crying")
})
