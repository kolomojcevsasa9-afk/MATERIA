import { activityPets, petNames, type PetName } from "./pets.ts"

const aliases: Record<string, PetName> = {
  idle: "happy",
  working: "typing",
  "working-thinking": "thinking",
  "working-wizard": "wizard",
  "working-debugger": "debugger",
  "working-typing": "typing",
  success: "celebrating",
  celebrate: "celebrating",
  error: "angry",
}

export function isPetName(value: unknown): value is PetName {
  return typeof value === "string" && (petNames as readonly string[]).includes(value)
}

export function parsePet(value: string): PetName | undefined {
  const normalized = value.trim().toLowerCase().replace(/^clawd-/, "")
  if (isPetName(normalized)) return normalized
  return aliases[normalized]
}

export function nextPet(current: PetName): PetName {
  return petNames[(petNames.indexOf(current) + 1) % petNames.length]
}

export function petForTool(name: string | undefined): PetName {
  const tool = name?.toLowerCase() ?? ""
  if (/^(edit|write|multiedit|patch|apply_patch|file_write|str_replace)/.test(tool)) return "coding"
  if (/debug|bash|shell|exec|test|terminal/.test(tool)) return "debugger"
  if (/task|agent|skill|web|mcp|search|fetch/.test(tool)) return "wizard"
  return "debugger"
}

export function errorPet(seed: number): PetName {
  const choices = activityPets.error
  return choices[Math.abs(Math.trunc(seed)) % choices.length]
}
