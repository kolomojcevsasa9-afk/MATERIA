#!/usr/bin/env node
import { execFileSync } from "node:child_process"
import { mkdir, readFile, writeFile } from "node:fs/promises"
import path from "node:path"
import { fileURLToPath } from "node:url"

const SOURCES = {
  happy: "clawd-happy.svg",
  bored: "clawd-bored.svg",
  thinking: "clawd-working-thinking.svg",
  wizard: "clawd-working-wizard.svg",
  debugger: "clawd-working-debugger.svg",
  coding: "clawd-coding.svg",
  typing: "clawd-working-typing.svg",
  celebrating: "clawd-celebrating.svg",
  cool: "clawd-cool.svg",
  angry: "clawd-angry.svg",
  crying: "clawd-crying.svg",
  dizzy: "clawd-dizzy.svg",
}

const GROUPS = {
  idle: ["happy", "bored"],
  thinking: ["thinking", "wizard", "debugger"],
  coding: ["coding", "typing"],
  success: ["celebrating", "cool"],
  error: ["angry", "crying", "dizzy"],
}

const WIDTH = 12
const HEIGHT = 10
const FRAME_COUNT = 8
const FRAME_STEP = 0.2
const IDENTITY = [1, 0, 0, 1, 0, 0]

function declarations(text) {
  const result = {}
  for (const item of text.split(";")) {
    const colon = item.indexOf(":")
    if (colon < 0) continue
    result[item.slice(0, colon).trim()] = item.slice(colon + 1).trim()
  }
  return result
}

function parseCss(text) {
  const css = text.replace(/\/\*[\s\S]*?\*\//g, "")
  const keyframes = {}
  const pattern = /@keyframes\s+([\w-]+)\s*\{/g
  let remainder = ""
  let last = 0
  for (let match; (match = pattern.exec(css)); ) {
    remainder += css.slice(last, match.index)
    const open = pattern.lastIndex - 1
    let depth = 1
    let close = open + 1
    for (; close < css.length && depth; close++) {
      if (css[close] === "{") depth++
      if (css[close] === "}") depth--
    }
    const body = css.slice(open + 1, close - 1)
    const stops = []
    const stopPattern = /([^{}]+)\{([^{}]*)\}/g
    for (let stop; (stop = stopPattern.exec(body)); ) {
      const style = declarations(stop[2])
      for (const selector of stop[1].split(",")) {
        const percent = Number.parseFloat(selector)
        if (Number.isFinite(percent)) stops.push({ at: percent / 100, style })
      }
    }
    keyframes[match[1]] = stops.sort((a, b) => a.at - b.at)
    last = close
    pattern.lastIndex = close
  }
  remainder += css.slice(last)

  const rules = {}
  const rulePattern = /([^{}]+)\{([^{}]*)\}/g
  for (let match; (match = rulePattern.exec(remainder)); ) {
    for (const selector of match[1].split(",")) {
      const className = /^\.([\w-]+)$/.exec(selector.trim())?.[1]
      if (className) rules[className] = { ...rules[className], ...declarations(match[2]) }
    }
  }
  return { keyframes, rules }
}

function decode(value) {
  return value
    .replace(/&quot;/g, '"')
    .replace(/&apos;/g, "'")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&amp;/g, "&")
}

function parseXml(source) {
  const root = { tag: "root", attrs: {}, children: [], text: "" }
  const stack = [root]
  const clean = source.replace(/<!--[\s\S]*?-->/g, "").replace(/<\?[\s\S]*?\?>/g, "")
  for (const token of clean.match(/<[^>]+>|[^<]+/g) ?? []) {
    if (!token.startsWith("<")) {
      stack.at(-1).text += token
      continue
    }
    if (token.startsWith("<!")) continue
    if (token.startsWith("</")) {
      stack.pop()
      continue
    }
    const tag = /^<\s*([\w:-]+)/.exec(token)?.[1]
    if (!tag) continue
    const attrs = {}
    const attrPattern = /([\w:-]+)\s*=\s*(?:"([^"]*)"|'([^']*)')/g
    for (let match; (match = attrPattern.exec(token)); ) attrs[match[1]] = decode(match[2] ?? match[3] ?? "")
    const node = { tag, attrs, children: [], text: "" }
    stack.at(-1).children.push(node)
    if (!token.endsWith("/>") ) stack.push(node)
  }
  return root.children.find((node) => node.tag === "svg")
}

function seconds(value, fallback = 0) {
  const match = /(-?[\d.]+)(ms|s)?/.exec(value ?? "")
  if (!match) return fallback
  return Number(match[1]) * (match[2] === "ms" ? 0.001 : 1)
}

function resolved(value, style) {
  return String(value ?? "").replace(/var\(\s*(--[\w-]+)\s*,\s*([^)]+)\)/g, (_, name, fallback) => style[name] ?? fallback)
}

function animation(style, keyframes) {
  const shorthand = resolved(style.animation, style)
  const name = shorthand.split(/\s+/).find((token) => keyframes[token])
  if (!name) return undefined
  const times = shorthand.match(/-?(?:\d+\.?\d*|\.\d+)(?:ms|s)\b/g) ?? []
  const timing = ["ease-in-out", "ease-in", "ease-out", "step-end", "linear", "ease"].find((item) =>
    shorthand.split(/\s+/).includes(item),
  )
  return {
    stops: keyframes[name],
    duration: seconds(times[0], 0),
    delay: seconds(resolved(style["animation-delay"], style), seconds(times[1], 0)),
    alternate: shorthand.split(/\s+/).includes("alternate") || style["animation-direction"] === "alternate",
    timing: style["animation-timing-function"] ?? timing ?? "linear",
  }
}

function transformParts(value) {
  const parts = []
  const pattern = /([\w-]+)\s*\(([^)]*)\)/g
  for (let match; (match = pattern.exec(value ?? "")); ) {
    parts.push({ name: match[1], values: match[2].match(/-?(?:\d+\.?\d*|\.\d+)(?:px|deg)?/g) ?? [] })
  }
  return parts
}

function interpolateTransform(from, to, amount) {
  const left = transformParts(from)
  const right = transformParts(to)
  if (left.length !== right.length || left.some((part, index) => part.name !== right[index]?.name)) {
    return amount < 1 ? from : to
  }
  return left
    .map((part, index) => {
      const other = right[index]
      const values = part.values.map((value, valueIndex) => {
        const next = other.values[valueIndex] ?? value
        const unit = /px|deg/.exec(value)?.[0] ?? /px|deg/.exec(next)?.[0] ?? ""
        const number = Number.parseFloat(value) + (Number.parseFloat(next) - Number.parseFloat(value)) * amount
        return `${Number(number.toFixed(4))}${unit}`
      })
      return `${part.name}(${values.join(" ")})`
    })
    .join(" ")
}

function ease(value, timing) {
  if (timing === "ease-in") return value * value
  if (timing === "ease-out") return 1 - (1 - value) ** 2
  if (timing === "ease-in-out" || timing === "ease") return value * value * (3 - 2 * value)
  return value
}

function animatedProperty(property, base, animation, time) {
  if (!animation || animation.duration <= 0) return base
  const stops = animation.stops.filter((stop) => stop.style[property] !== undefined)
  if (!stops.length) return base
  const values = stops.map((stop) => ({ at: stop.at, value: stop.style[property] }))
  if (values[0].at > 0) values.unshift({ at: 0, value: base })
  if (values.at(-1).at < 1) values.push({ at: 1, value: base })

  const raw = (time - animation.delay) / animation.duration
  if (raw < 0) return base
  const iteration = Math.floor(raw)
  let phase = raw - iteration
  if (animation.alternate && iteration % 2) phase = 1 - phase
  if (phase <= values[0].at) return values[0].value
  if (phase >= values.at(-1).at) return values.at(-1).value

  let index = 0
  while (index < values.length - 2 && phase > values[index + 1].at) index++
  const left = values[index]
  const right = values[index + 1]
  let amount = (phase - left.at) / (right.at - left.at || 1)
  if (animation.timing === "step-end") amount = 0
  else amount = ease(amount, animation.timing)
  if (property === "transform") return interpolateTransform(left.value, right.value, amount)
  const from = Number.parseFloat(left.value)
  const to = Number.parseFloat(right.value)
  if (Number.isFinite(from) && Number.isFinite(to)) return String(from + (to - from) * amount)
  return amount < 1 ? left.value : right.value
}

function nodeStyle(node, rules) {
  const style = {}
  for (const key of ["fill", "opacity", "transform-origin", "transform-box"]) {
    if (node.attrs[key] !== undefined) style[key] = node.attrs[key]
  }
  for (const name of node.attrs.class?.split(/\s+/) ?? []) Object.assign(style, rules[name])
  Object.assign(style, declarations(node.attrs.style ?? ""))
  return style
}

function multiply(left, right) {
  const [a, b, c, d, e, f] = left
  const [g, h, i, j, k, l] = right
  return [a * g + c * h, b * g + d * h, a * i + c * j, b * i + d * j, a * k + c * l + e, b * k + d * l + f]
}

function translation(x, y) {
  return [1, 0, 0, 1, x, y]
}

function transformMatrix(value) {
  let matrix = IDENTITY
  for (const part of transformParts(value)) {
    const values = part.values.map(Number.parseFloat)
    let next = IDENTITY
    if (part.name === "translate") next = translation(values[0] ?? 0, values[1] ?? 0)
    if (part.name === "translateX") next = translation(values[0] ?? 0, 0)
    if (part.name === "translateY") next = translation(0, values[0] ?? 0)
    if (part.name === "scale") next = [values[0] ?? 1, 0, 0, values[1] ?? values[0] ?? 1, 0, 0]
    if (part.name === "scaleX") next = [values[0] ?? 1, 0, 0, 1, 0, 0]
    if (part.name === "scaleY") next = [1, 0, 0, values[0] ?? 1, 0, 0]
    if (part.name === "rotate") {
      const angle = ((values[0] ?? 0) * Math.PI) / 180
      const cos = Math.cos(angle)
      const sin = Math.sin(angle)
      next = [cos, sin, -sin, cos, 0, 0]
      if (values.length >= 3) next = multiply(multiply(translation(values[1], values[2]), next), translation(-values[1], -values[2]))
    }
    matrix = multiply(matrix, next)
  }
  return matrix
}

function apply(matrix, point) {
  return [matrix[0] * point[0] + matrix[2] * point[1] + matrix[4], matrix[1] * point[0] + matrix[3] * point[1] + matrix[5]]
}

function pathPolygons(value) {
  const tokens = value.match(/[MmLlHhVvZz]|-?(?:\d+\.?\d*|\.\d+)(?:e-?\d+)?/g) ?? []
  const polygons = []
  let polygon
  let command
  let x = 0
  let y = 0
  let index = 0
  while (index < tokens.length) {
    const token = tokens[index++]
    if (/^[A-Za-z]$/.test(token)) {
      command = token
      continue
    }
    const number = Number(token)
    if (!command) continue
    const relative = command === command.toLowerCase()
    if (command.toLowerCase() === "m" || command.toLowerCase() === "l") {
      x = relative ? x + number : number
      const next = Number(tokens[index++])
      y = relative ? y + next : next
      if (command.toLowerCase() === "m" || !polygon) {
        polygon = []
        polygons.push(polygon)
      }
      polygon.push([x, y])
      if (command.toLowerCase() === "m") command = relative ? "l" : "L"
    } else if (command.toLowerCase() === "h") {
      x = relative ? x + number : number
      polygon?.push([x, y])
    } else if (command.toLowerCase() === "v") {
      y = relative ? y + number : number
      polygon?.push([x, y])
    }
  }
  return polygons.filter((item) => item.length > 2)
}

function polygons(node) {
  if (node.tag === "polygon") {
    const numbers = node.attrs.points?.match(/-?(?:\d+\.?\d*|\.\d+)/g)?.map(Number) ?? []
    const points = []
    for (let index = 0; index < numbers.length; index += 2) points.push([numbers[index], numbers[index + 1]])
    return [points]
  }
  if (node.tag === "path") return pathPolygons(node.attrs.d ?? "")
  return []
}

function shape(node) {
  if (node.tag === "rect") {
    return {
      kind: "rect",
      x: Number(node.attrs.x ?? 0),
      y: Number(node.attrs.y ?? 0),
      width: Number(node.attrs.width ?? 0),
      height: Number(node.attrs.height ?? 0),
    }
  }
  if (node.tag === "circle") {
    return { kind: "circle", x: Number(node.attrs.cx ?? 0), y: Number(node.attrs.cy ?? 0), radius: Number(node.attrs.r ?? 0) }
  }
  if (node.tag === "polygon" || node.tag === "path") return { kind: "polygons", polygons: polygons(node) }
  return undefined
}

function color(value) {
  const named = { black: "#000000", white: "#FFFFFF" }
  const input = named[value?.toLowerCase()] ?? value
  if (!input || input === "none") return undefined
  const short = /^#([\da-f]{3})$/i.exec(input)
  if (short) return `#${[...short[1]].map((digit) => digit + digit).join("")}`.toUpperCase()
  const full = /^#([\da-f]{6})$/i.exec(input)
  return full ? `#${full[1]}`.toUpperCase() : "#000000"
}

function collectDefinitions(node, result = new Map()) {
  if (node.attrs?.id) result.set(node.attrs.id, node)
  for (const child of node.children ?? []) collectDefinitions(child, result)
  return result
}

function origin(node, style, measure) {
  const value = style["transform-origin"] ?? "0 0"
  let parts = value.split(/\s+/)
  if (["top", "bottom"].includes(parts[0])) parts = [parts[1] ?? "center", parts[0]]
  const box = measure(node)
  const axis = (part, horizontal) => {
    const lower = part?.toLowerCase() ?? "0"
    if (["left", "top"].includes(lower)) return box?.[horizontal ? 0 : 1] ?? 0
    if (["right", "bottom"].includes(lower)) return box?.[horizontal ? 2 : 3] ?? 0
    if (lower === "center") return box ? (box[horizontal ? 0 : 1] + box[horizontal ? 2 : 3]) / 2 : 0
    if (lower.endsWith("%") && box) {
      const start = box[horizontal ? 0 : 1]
      return start + ((box[horizontal ? 2 : 3] - start) * Number.parseFloat(lower)) / 100
    }
    return Number.parseFloat(lower) || 0
  }
  return [axis(parts[0], true), axis(parts[1], false)]
}

function boundsOf(node, definitions, matrix = IDENTITY, cache = new Map()) {
  if (cache.has(node)) return cache.get(node)
  let current = multiply(matrix, transformMatrix(node.attrs.transform))
  if (node.tag === "use") current = multiply(current, translation(Number(node.attrs.x ?? 0), Number(node.attrs.y ?? 0)))
  let bounds
  const merge = (other) => {
    if (!other) return
    bounds = bounds
      ? [Math.min(bounds[0], other[0]), Math.min(bounds[1], other[1]), Math.max(bounds[2], other[2]), Math.max(bounds[3], other[3])]
      : other
  }
  const include = (points) => {
    for (const point of points) {
      const [x, y] = apply(current, point)
      merge([x, y, x, y])
    }
  }
  const item = shape(node)
  if (item?.kind === "rect") {
    include([
      [item.x, item.y],
      [item.x + item.width, item.y],
      [item.x + item.width, item.y + item.height],
      [item.x, item.y + item.height],
    ])
  } else if (item?.kind === "circle") {
    include([
      [item.x - item.radius, item.y - item.radius],
      [item.x + item.radius, item.y + item.radius],
    ])
  } else if (item?.kind === "polygons") {
    for (const polygon of item.polygons) include(polygon)
  }
  if (node.tag === "use") {
    const reference = definitions.get(node.attrs.href?.slice(1))
    if (reference) merge(boundsOf(reference, definitions, current, new Map()))
  } else if (node.tag !== "defs") {
    for (const child of node.children ?? []) merge(boundsOf(child, definitions, current, new Map()))
  }
  cache.set(node, bounds)
  return bounds
}

function clampAnimatedTranslations(value) {
  return value.replace(/(translateX|translateY|translate)\(([^)]*)\)/g, (_, name, input) => {
    const values = input.match(/-?(?:\d+\.?\d*|\.\d+)(?:px)?/g) ?? []
    const clamped = values.map((item) => `${Math.max(-3, Math.min(3, Number.parseFloat(item)))}px`)
    return `${name}(${clamped.join(" ")})`
  })
}

function flatten(svg, definitions, rules, keyframes, time) {
  const result = []
  const measure = (node) => boundsOf({ ...node, attrs: { ...node.attrs, transform: undefined } }, definitions)
  const visit = (node, parent) => {
    if (["defs", "style"].includes(node.tag)) return
    if (node.attrs.id === "ground-shadow" || /(^|\s)[\w-]*shadow[\w-]*(?=\s|$)/.test(node.attrs.class ?? "")) return
    const style = nodeStyle(node, rules)
    const motion = animation(style, keyframes)
    let matrix = multiply(parent.matrix, transformMatrix(node.attrs.transform))
    const animated = animatedProperty("transform", style.transform ?? "", motion, time)
    if (animated) {
      const [x, y] = origin(node, style, measure)
      matrix = multiply(matrix, multiply(multiply(translation(x, y), transformMatrix(clampAnimatedTranslations(animated))), translation(-x, -y)))
    }
    const opacity = parent.opacity * Number(animatedProperty("opacity", style.opacity ?? "1", motion, time))
    const fill = style.fill === undefined ? parent.fill : color(style.fill)
    const particle = parent.particle || (node.attrs.class ?? "").split(/\s+/).some((name) =>
      /^(spark|sparkles|magic-star|s[1-4]$|data-|d[1-7]$|confetti|steam|star|bracket)/.test(name),
    )
    if (node.tag === "use") {
      const reference = definitions.get(node.attrs.href?.slice(1))
      if (reference) {
        visit(reference, {
          matrix: multiply(matrix, translation(Number(node.attrs.x ?? 0), Number(node.attrs.y ?? 0))),
          opacity,
          fill,
          particle,
        })
      }
      return
    }
    const item = shape(node)
    if (item && fill) result.push({ ...item, matrix, opacity, fill, bounded: !particle })
    for (const child of node.children ?? []) visit(child, { matrix, opacity, fill, particle })
  }
  visit(svg, { matrix: IDENTITY, opacity: 1, fill: "#000000", particle: false })
  return result
}

function insidePolygon(point, polygon) {
  let inside = false
  for (let index = 0, previous = polygon.length - 1; index < polygon.length; previous = index++) {
    const [x, y] = polygon[index]
    const [px, py] = polygon[previous]
    if (y > point[1] !== py > point[1] && point[0] < ((px - x) * (point[1] - y)) / (py - y) + x) inside = !inside
  }
  return inside
}

function contains(item, point) {
  const [a, b, c, d, e, f] = item.matrix
  const determinant = a * d - b * c
  if (!determinant) return false
  const x = point[0] - e
  const y = point[1] - f
  const local = [(d * x - c * y) / determinant, (-b * x + a * y) / determinant]
  if (item.kind === "rect") {
    return local[0] >= item.x && local[0] <= item.x + item.width && local[1] >= item.y && local[1] <= item.y + item.height
  }
  if (item.kind === "circle") return (local[0] - item.x) ** 2 + (local[1] - item.y) ** 2 <= item.radius ** 2
  return item.polygons.some((polygon) => insidePolygon(local, polygon))
}

const BODY = "#DE886D"
const INK = "#000000"

function solidBody(pixels, name, frame) {
  const result = Array.from({ length: HEIGHT }, () => Array(WIDTH).fill(undefined))
  const put = (x, y, fill = BODY) => {
    if (x >= 0 && x < WIDTH && y >= 0 && y < HEIGHT) result[y][x] = fill
  }

  // A pixel-perfect version of clawd-static-base.svg. Keeping the torso on
  // integer boundaries avoids the cracks introduced by fractional scaling.
  for (let y = 0; y <= 5; y++) for (let x = 2; x <= 9; x++) put(x, y)
  for (let y = 2; y <= 3; y++) for (const x of [0, 1, 10, 11]) put(x, y)
  for (let y = 6; y <= 7; y++) for (const x of [2, 4, 7, 9]) put(x, y)

  // Keep hats, laptops, tears, confetti and other non-body SVG details.
  for (let y = 0; y < HEIGHT; y++) {
    for (let x = 0; x < WIDTH; x++) {
      const fill = pixels[y][x]
      if (!fill || fill === BODY) continue
      if (fill === INK && name !== "debugger") continue
      if (name === "debugger" && fill === INK && x < 5) continue
      result[y][x] = fill
    }
  }

  const eye = (x, y, fill = INK) => put(x, y, fill)
  const regularEyes = (shift = 0, blink = false) => {
    for (const x of [3 + shift, 8 + shift]) {
      eye(x, 3)
      if (!blink) eye(x, 2)
    }
  }

  if (["happy", "thinking", "wizard", "coding", "typing", "celebrating"].includes(name)) {
    const scanning = ["coding", "typing", "thinking"].includes(name)
    const shifts = scanning ? [-1, 0, 0, 1, 1, 0, -1, -1] : [0, 0, 0, 0, 0, 0, 0, 0]
    regularEyes(shifts[frame], frame === 5 && ["happy", "wizard"].includes(name))
    if (name === "happy" && [2, 3, 4].includes(frame)) eye(11, frame === 3 ? 1 : 0, "#FFD700")
    if (name === "celebrating") {
      const confetti = ["#FF4444", "#FFD700", "#44FF44", "#4488FF", "#FF44FF", "#FF8800"]
      eye(0, frame % 3, confetti[frame % confetti.length])
      eye(11, (frame + 1) % 3, confetti[(frame + 3) % confetti.length])
    }
  } else if (name === "bored") {
    const shift = [0, 0, 1, 1, 0, 0, -1, -1][frame]
    for (const x of [3, 4, 7, 8]) eye(x, 2)
    eye(3 + shift, 3)
    eye(7 + shift, 3)
  } else if (name === "cool") {
    for (let y = 2; y <= 3; y++) {
      for (const x of [2, 3, 4, 5, 6, 7, 8, 9]) eye(x, y, "#111111")
    }
    if (frame % 2 === 0) eye(3, 2, "#FFFFFF")
  } else if (name === "angry") {
    eye(3, 2)
    eye(8, 2)
    eye(4, 3)
    eye(7, 3)
    eye(4, 4)
    eye(7, 4)
  } else if (name === "crying") {
    for (const [x, y] of [[3, 2], [4, 3], [5, 2], [7, 2], [8, 3], [9, 2]]) eye(x, y)
    const left = 4 + (frame % 3)
    const right = 4 + ((frame + 1) % 3)
    eye(3, 4, "#40C4FF")
    eye(3, left, "#40C4FF")
    eye(8, 4, "#40C4FF")
    eye(8, right, "#40C4FF")
  } else if (name === "dizzy") {
    for (const start of [2, 7]) {
      eye(start, 2)
      eye(start + 2, 2)
      eye(start + 1, 3)
      eye(start, 4)
      eye(start + 2, 4)
    }
  } else if (name === "debugger") {
    eye(3, 3)
  }
  return result
}

function rasterize(frames, name) {
  const visible = frames.flat().filter((item) => item.bounded && item.opacity > 0.05)
  const bounds = [Infinity, Infinity, -Infinity, -Infinity]
  for (const item of visible) {
    let points
    if (item.kind === "rect") {
      points = [
        [item.x, item.y],
        [item.x + item.width, item.y],
        [item.x + item.width, item.y + item.height],
        [item.x, item.y + item.height],
      ]
    } else if (item.kind === "circle") {
      points = [
        [item.x - item.radius, item.y - item.radius],
        [item.x + item.radius, item.y + item.radius],
      ]
    } else points = item.polygons.flat()
    for (const point of points) {
      const [x, y] = apply(item.matrix, point)
      bounds[0] = Math.min(bounds[0], x)
      bounds[1] = Math.min(bounds[1], y)
      bounds[2] = Math.max(bounds[2], x)
      bounds[3] = Math.max(bounds[3], y)
    }
  }
  if (!Number.isFinite(bounds[0])) throw new Error("SVG has no visible pixel shapes")
  bounds[0] -= 0.5
  bounds[1] -= 0.5
  bounds[2] += 0.5
  bounds[3] += 0.5
  const scale = Math.min(WIDTH / (bounds[2] - bounds[0]), HEIGHT / (bounds[3] - bounds[1]))
  const offsetX = (WIDTH - (bounds[2] - bounds[0]) * scale) / 2
  const offsetY = (HEIGHT - (bounds[3] - bounds[1]) * scale) / 2
  const samples = 4

  return frames.map((items, frame) => {
    const pixels = Array.from({ length: HEIGHT }, () => Array(WIDTH).fill(undefined))
    for (let py = 0; py < HEIGHT; py++) {
      for (let px = 0; px < WIDTH; px++) {
        const votes = new Map()
        for (let sy = 0; sy < samples; sy++) {
          for (let sx = 0; sx < samples; sx++) {
            const x = bounds[0] + (px + (sx + 0.5) / samples - offsetX) / scale
            const y = bounds[1] + (py + (sy + 0.5) / samples - offsetY) / scale
            let top
            for (const item of items) {
              if (item.opacity > 0.12 && contains(item, [x, y])) top = item.fill
            }
            if (top) votes.set(top, (votes.get(top) ?? 0) + 1)
          }
        }
        let best = 0
        for (const [fill, count] of votes) {
          if (count > best) {
            pixels[py][px] = fill
            best = count
          }
        }
      }
    }
    return pixelsToFrame(solidBody(pixels, name, frame))
  })
}

export function pixelsToFrame(pixels) {
  const lines = []
  for (let y = 0; y < pixels.length; y += 2) {
    const runs = []
    for (let x = 0; x < pixels[0].length; x++) {
      const top = pixels[y][x]
      const bottom = pixels[y + 1]?.[x]
      let glyph = " "
      let foreground
      let background
      if (top && bottom && top === bottom) {
        glyph = "█"
        foreground = top
      } else if (top && bottom) {
        glyph = "▀"
        foreground = top
        background = bottom
      } else if (top) {
        glyph = "▀"
        foreground = top
      } else if (bottom) {
        glyph = "▄"
        foreground = bottom
      }
      const previous = runs.at(-1)
      if (previous && previous[1] === foreground && previous[2] === background) previous[0] += glyph
      else runs.push(background ? [glyph, foreground, background] : foreground ? [glyph, foreground] : [glyph])
    }
    lines.push(runs)
  }
  return lines
}

function convertPet(source, name) {
  const svg = parseXml(source)
  if (!svg) throw new Error("No root <svg> element")
  const css = svg.children.filter((node) => node.tag === "style").map((node) => node.text).join("\n")
  const styleText = []
  const findStyles = (node) => {
    if (node.tag === "style") styleText.push(node.text)
    for (const child of node.children ?? []) findStyles(child)
  }
  findStyles(svg)
  const { rules, keyframes } = parseCss([css, ...styleText].join("\n"))
  const definitions = collectDefinitions(svg)
  const frames = Array.from({ length: FRAME_COUNT }, (_, index) => flatten(svg, definitions, rules, keyframes, index * FRAME_STEP))
  return { width: WIDTH, height: HEIGHT / 2, frames: rasterize(frames, name) }
}

function ansi(run) {
  const codes = []
  for (const [index, prefix] of [[1, 38], [2, 48]]) {
    const value = run[index]
    if (!value) continue
    const [r, g, b] = value.match(/[\da-f]{2}/gi).map((hex) => Number.parseInt(hex, 16))
    codes.push(`\u001b[${prefix};2;${r};${g};${b}m`)
  }
  return `${codes.join("")}${run[0]}\u001b[0m`
}

async function main() {
  const args = process.argv.slice(2)
  const sourceDirectory = args.find((arg) => !arg.startsWith("--")) ?? process.env.CLAWD_PET_SOURCE
  if (!sourceDirectory) {
    console.error("Usage: node scripts/convert.mjs /path/to/clawd-pet [--preview]")
    process.exitCode = 1
    return
  }
  const output = fileURLToPath(new URL("../src/pets.ts", import.meta.url))
  const pets = {}
  for (const [name, filename] of Object.entries(SOURCES)) {
    const source = await readFile(path.join(sourceDirectory, "public", "pets", filename), "utf8")
    pets[name] = convertPet(source, name)
    const unique = new Set(pets[name].frames.map((frame) => JSON.stringify(frame))).size
    console.log(`${name.padEnd(11)} ${WIDTH}x${HEIGHT / 2}, ${FRAME_COUNT} frames (${unique} unique)`)
    if (args.includes("--preview")) {
      console.log(pets[name].frames[0].map((line) => line.map(ansi).join("")).join("\n"))
    }
  }
  let commit = "unknown"
  try {
    commit = execFileSync("git", ["-C", sourceDirectory, "rev-parse", "HEAD"], { encoding: "utf8" }).trim()
  } catch {}
  await mkdir(path.dirname(output), { recursive: true })
  const banner = `// Generated by scripts/convert.mjs from abderrahimghazali/clawd-pet.\n// Upstream commit: ${commit}. Do not edit by hand.\n`
  const body = `${banner}
export const petNames = ${JSON.stringify(Object.keys(SOURCES))} as const
export type PetName = (typeof petNames)[number]
export type Activity = keyof typeof activityPets
export type Run = readonly [text: string, foreground?: string, background?: string]
export type Sprite = {
  readonly width: number
  readonly height: number
  readonly frames: readonly (readonly (readonly Run[])[])[]
}

export const activityPets = ${JSON.stringify(GROUPS, null, 2)} as const satisfies Record<string, readonly PetName[]>
export const pets: Record<PetName, Sprite> = ${JSON.stringify(pets, null, 2)}
`
  await writeFile(output, body)
  console.log(`Wrote ${path.relative(process.cwd(), output)}`)
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) await main()
