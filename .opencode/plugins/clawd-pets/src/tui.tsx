import { Plugin } from "@opencode/plugin/tui"
import type { Context } from "@opencode/plugin/tui/plugin"
import { For, Show, createSignal } from "solid-js"
import { errorPet, isPetName, nextPet, parsePet, petForTool } from "./activity.ts"
import { pets, type PetName } from "./pets.ts"

type Timer = ReturnType<typeof setTimeout>
type Mode = "auto" | "manual"

function numberOption(value: unknown, fallback: number, minimum: number, maximum: number) {
  return typeof value === "number" && Number.isFinite(value) ? Math.max(minimum, Math.min(maximum, value)) : fallback
}

function Clawd(props: { name: PetName; frame: number }) {
  const sprite = () => pets[props.name]
  const frame = () => sprite().frames[props.frame % sprite().frames.length]

  return (
    <box
      position="absolute"
      top={0}
      left={1}
      width={sprite().width}
      height={sprite().height}
      flexDirection="column"
    >
      <For each={frame()}>
        {(line) => (
          <text height={1} width={sprite().width} wrapMode="none" selectable={false}>
            <For each={line}>
              {(run) => (
                <span style={{ fg: run[1], bg: run[2] }}>
                  {run[0]}
                </span>
              )}
            </For>
          </text>
        )}
      </For>
    </box>
  )
}

export default Plugin.define({
  id: "clawd-pets",
  setup(context: Context) {
    const [settings, updateSettings] = context.storage.store("settings", {
      initial: {
        visible: context.options.visible !== false,
        mode: "auto" as Mode,
        pet: "happy" as PetName,
      },
    })
    const [name, setName] = createSignal<PetName>(isPetName(settings.pet) ? settings.pet : "happy")
    const [frame, setFrame] = createSignal(0)
    const frameMs = numberOption(context.options.frameMs, 180, 80, 2000)
    const idleAfterMs = numberOption(context.options.idleAfterMs, 20_000, 1000, 600_000)
    const successMs = numberOption(context.options.successMs, 4500, 500, 30_000)
    const toolNames = new Map<string, string>()
    const toolMoods = new Map<string, PetName>()
    let transientTimer: Timer | undefined
    let idleTimer: Timer | undefined
    let transient = false

    const clearTransient = () => {
      if (transientTimer) clearTimeout(transientTimer)
      transientTimer = undefined
      transient = false
    }
    const clearIdle = () => {
      if (idleTimer) clearTimeout(idleTimer)
      idleTimer = undefined
    }
    const manual = () => settings.mode === "manual"
    const scheduleBored = (delay = idleAfterMs) => {
      clearIdle()
      idleTimer = setTimeout(() => {
        if (!transient && !manual()) setName("bored")
      }, delay)
    }
    const isBusy = () => {
      const route = context.ui.router.current()
      return route.type === "session" && context.data.session.status(route.sessionID) === "running"
    }
    const settle = (fallback: PetName | (() => PetName)) => {
      const next = typeof fallback === "function" ? fallback() : fallback
      setName(next)
      if (next === "happy" || next === "bored") scheduleBored()
    }
    const show = (next: PetName) => {
      if (manual()) return
      clearTransient()
      clearIdle()
      setName(next)
      if (next === "happy" || next === "bored") scheduleBored()
    }
    const flash = (next: PetName, duration: number, fallback: PetName | (() => PetName)) => {
      if (manual()) return
      clearTransient()
      clearIdle()
      transient = true
      setName(next)
      transientTimer = setTimeout(() => {
        transient = false
        transientTimer = undefined
        settle(fallback)
      }, duration)
    }
    const idle = () => {
      if (!transient) show("happy")
    }
    const thinkingFallback = () => (isBusy() ? "thinking" : "happy")
    const relevant = (sessionID: string) => {
      const route = context.ui.router.current()
      if (route.type !== "session") return false
      if (route.sessionID === sessionID) return true
      try {
        return context.data.session.root(route.sessionID) === context.data.session.root(sessionID)
      } catch {
        return false
      }
    }
    const toolKey = (sessionID: string, id: string) => `${sessionID}:${id}`
    const rememberTool = (sessionID: string, id: string, tool?: string) => {
      const key = toolKey(sessionID, id)
      if (tool) toolNames.set(key, tool)
      const mood = petForTool(tool ?? toolNames.get(key))
      toolMoods.set(key, mood)
      return mood
    }

    const stopListening = context.data.listen(({ details: event }) => {
      if (!("sessionID" in event.data) || !relevant(event.data.sessionID)) return
      const sessionID = event.data.sessionID

      switch (event.type) {
        case "session.execution.started":
        case "session.reasoning.started":
        case "session.reasoning.delta":
          show("thinking")
          break
        case "session.text.started":
        case "session.text.delta":
          show("typing")
          break
        case "session.tool.input.started": {
          const mood = rememberTool(sessionID, event.data.id, event.data.name)
          show(mood)
          break
        }
        case "session.tool.input.delta": {
          const key = toolKey(sessionID, event.data.id)
          show(toolMoods.get(key) === "coding" ? "coding" : "typing")
          break
        }
        case "session.tool.called":
        case "session.tool.progress":
          show(rememberTool(sessionID, event.data.id))
          break
        case "session.tool.success":
          flash("cool", 1100, thinkingFallback)
          break
        case "session.tool.failed":
          flash(errorPet(event.created), 2800, thinkingFallback)
          break
        case "session.execution.succeeded":
          flash("celebrating", successMs, "happy")
          break
        case "session.execution.failed":
          flash(errorPet(event.created), 5500, "happy")
          break
        case "session.execution.interrupted":
          show("bored")
          break
        case "session.retry.scheduled":
          flash("crying", 2500, "thinking")
          break
        case "session.status":
          if (event.data.status.type === "busy") show("thinking")
          if (event.data.status.type === "idle") idle()
          if (event.data.status.type === "retry") flash("crying", 2500, "thinking")
          break
        case "session.idle":
          idle()
          break
        case "permission.asked":
          show("wizard")
          break
        case "permission.replied":
          show("thinking")
          break
      }
    })

    const frameTimer = context.options.animate === false
      ? undefined
      : setInterval(() => setFrame((current) => (current + 1) % 1_000_000), frameMs)
    const removeSlot = context.ui.slot({
      append: "app",
      render: () => (
        <Show when={settings.visible}>
          <Clawd name={name()} frame={frame()} />
        </Show>
      ),
    })

    const setManual = async (next: PetName) => {
      clearTransient()
      clearIdle()
      setName(next)
      await updateSettings((draft) => {
        draft.visible = true
        draft.mode = "manual"
        draft.pet = next
      })
      context.ui.toast.show({ title: "Clawd", message: `${next} · ручной режим (/clawd auto)` })
    }
    const cycle = () => setManual(nextPet(name()))

    context.keymap.layer(() => ({
      mode: "global",
      priority: 10,
      commands: [
        {
          id: "clawd.cycle",
          title: "Clawd: эмоция, скрытие или автоматический режим",
          description: "/clawd [эмоция|next|auto|hide|show|list]",
          group: "Clawd",
          palette: true,
          suggested: true,
          slash: { name: "clawd", arguments: true },
          run: async (input) => {
            const argument = input?.trim().toLowerCase().split(/\s+/)[0] ?? ""
            if (!argument || argument === "next") {
              await cycle()
              return
            }
            if (argument === "hide" || argument === "off") {
              await updateSettings((draft) => {
                draft.visible = false
              })
              context.ui.toast.show({ title: "Clawd", message: "Маскот скрыт · /clawd show" })
              return
            }
            if (argument === "show" || argument === "on") {
              await updateSettings((draft) => {
                draft.visible = true
              })
              context.ui.toast.show({ title: "Clawd", message: `Маскот показан · ${name()}` })
              return
            }
            if (argument === "auto" || argument === "automatic") {
              clearTransient()
              clearIdle()
              await updateSettings((draft) => {
                draft.mode = "auto"
              })
              show(isBusy() ? "thinking" : "happy")
              context.ui.toast.show({ title: "Clawd", message: "Автоматические эмоции включены" })
              return
            }
            if (argument === "list" || argument === "help") {
              context.ui.toast.show({
                title: "Clawd",
                message: `${Object.keys(pets).join(", ")} · auto · hide · show`,
                duration: 7000,
              })
              return
            }
            const selected = parsePet(argument)
            if (selected) {
              await setManual(selected)
              return
            }
            context.ui.toast.show({
              title: "Clawd",
              message: `Неизвестная эмоция «${argument}». Используйте /clawd list`,
              variant: "error",
            })
          },
        },
      ],
      bindings: ["clawd.cycle"],
    }))

    if (!manual()) scheduleBored()
    return () => {
      stopListening()
      removeSlot()
      clearTransient()
      clearIdle()
      if (frameTimer) clearInterval(frameTimer)
      toolNames.clear()
      toolMoods.clear()
    }
  },
})
