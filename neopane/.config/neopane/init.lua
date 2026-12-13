-- Rex floats-only pane provider for neopane.
-- Keeps all Neovim splits (snacks.explorer, :vsplit, :split) and tab pages
-- inside the Neovim pane, while opening focusable floats (pickers, harpoon, ...)
-- as native Rex floating panes.
--
-- Escape hatches:
--   neopane --provider rex    -> built-in Rex provider (splits + floats)
--   neopane --provider none   -> no pane provider (everything in-pane)
--   set -U NEOPANE_OFF 1      -> plain nvim (in fish)

---@type neopane.Config
return {
  provider = function(attach)
    if attach.provider == "rex" then
      return "rex"
    end

    -- Let neopane's built-in detection handle nested multiplexers (tmux/zellij/herdr
    -- inside Rex) and non-Rex terminals.
    local default = neopane.default(attach)
    if default ~= "rex" then
      return default
    end

    local bin = neopane.which("neopane-rex-floats")
    if not bin and attach.env.HOME then
      bin = neopane.which(attach.env.HOME .. "/.cargo/bin/neopane-rex-floats")
    end
    if not bin then
      return "rex"
    end

    local res = neopane.run({ bin, "resolve" }, { timeout = 1.5 })
    if not res.ok then
      -- Stale REX_* leaked into another terminal, or unreachable Rex server:
      -- choose no provider silently instead of failing with a config error.
      if res.stderr and res.stderr ~= "" then
        print(res.stderr)
      end
      return nil
    end

    local session_id = res.stdout:match("^%s*(.-)%s*$")
    if not session_id or session_id == "" then
      return nil
    end

    ---@type neopane.Provider
    return {
      name = "rex-floats",
      protocols = { 1 },
      context_vars = { "REX_SERVER" },
      find_vars = { "REX_BLOCK" },
      find = { bin, "--session", session_id, "find" },
      open_float = { bin, "--session", session_id, "open-float" },
      close = { bin, "--session", session_id, "close" },
      focus = { bin, "--session", session_id, "focus" },
      focus_direction = { bin, "--session", session_id, "focus-direction" },
      report_layout = { bin, "--session", session_id, "report-layout" },
      events = { bin, "--session", session_id, "events" },
    }
  end,
}
