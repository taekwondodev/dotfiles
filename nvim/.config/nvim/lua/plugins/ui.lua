return {
    { "nvim-tree/nvim-web-devicons", lazy = true },
    { "mskelton/termicons.nvim", dependencies = { "nvim-tree/nvim-web-devicons" }, opts = {} },

    -- Ayu mirage: transparent bg lets the terminal bg bleed through
    {
        "Shatur/neovim-ayu",
        lazy = false,
        priority = 1000,
        config = function()
            require("ayu").setup({
                mirage = true,
                overrides = {
                    Normal = { bg = "None" },
                    NormalFloat = { bg = "None" },
                    NormalNC = { bg = "None" },
                },
            })
            vim.cmd.colorscheme("ayu-mirage")
            vim.api.nvim_set_hl(0, "SnacksDashboardHeader", { fg = "#5ccfe6" })
            vim.api.nvim_set_hl(0, "SnacksPickerDirectory", { link = "Normal" })
            -- Dim only git-ignored paths: ayu styles hidden (dot) paths like ignored ones.
            vim.api.nvim_set_hl(0, "SnacksPickerPathHidden", { link = "SnacksPickerFile" })
        end,
    },

    -- Buffer tab bar
    {
        "akinsho/bufferline.nvim",
        event = "VeryLazy",
        opts = {
            options = {
                separator_style = "slope",
            },
        },
    },

    -- Fancy cmdline, messages and popups
    {
        "folke/noice.nvim",
        event = "VeryLazy",
        dependencies = { "MunifTanjim/nui.nvim" },
        opts = {
            lsp = {
                override = {
                    ["vim.lsp.util.convert_input_to_markdown_lines"] = true,
                    ["vim.lsp.util.stylize_markdown"] = true,
                    ["cmp.entry.get_documentation"] = true,
                },
            },
            routes = {
                {
                    filter = {
                        event = "msg_show",
                        find = "%d+L, %d+B",
                    },
                    view = "mini",
                },
                {
                    filter = { event = "notify", find = "No information available" },
                    opts = { skip = true },
                },
            },
            presets = {
                bottom_search = true,
                command_palette = true,
                long_message_to_split = true,
                lsp_doc_border = true,
            },
        },
        keys = {
            { "<S-Enter>", function() require("noice").redirect(vim.fn.getcmdline()) end, mode = "c", desc = "Redirect Cmdline" },
            { "<c-f>", function() if not require("noice.lsp").scroll(4) then return "<c-f>" end end, silent = true, expr = true, desc = "Scroll Forward", mode = { "i", "n", "s" } },
            { "<c-b>", function() if not require("noice.lsp").scroll(-4) then return "<c-b>" end end, silent = true, expr = true, desc = "Scroll Backward", mode = { "i", "n", "s" } },
        },
        config = function(_, opts)
            if vim.o.filetype == "lazy" then
                vim.cmd([[messages clear]])
            end
            require("noice").setup(opts)

            -- neopane composites in-pane floats without clamping them to the viewport
            -- and reports external splits at (0, 0), so noice's cursor-relative hover
            -- (anchor="SE", max_width=120) clips off-screen and its editor-relative
            -- scrollbar detaches from the popup. Keep cursor-relative popups inside
            -- the active window with anchor="NW" and anchor scrollbars to their window.
            if vim.g.neopane == 1 then
                local NuiView = require("noice.view.nui")
                local Scrollbar = require("noice.view.scrollbar")
                local Util = require("noice.util")
                local neopane = require("config.neopane")

                local orig_update_options = NuiView.update_options
                function NuiView:update_options()
                    local rel = self._opts.relative
                    local is_cursor_popup = self._opts.type == "popup"
                        and (rel == "cursor" or (type(rel) == "table" and rel.type == "cursor"))

                    orig_update_options(self)

                    if not is_cursor_popup then
                        return
                    end

                    local curwin = vim.api.nvim_get_current_win()
                    if
                        not vim.api.nvim_win_is_valid(curwin)
                        or (
                            self._nui
                            and (
                                curwin == self._nui.winid
                                or (self._nui.border and curwin == self._nui.border.winid)
                            )
                        )
                    then
                        return
                    end

                    local size = self._opts.size
                    if type(size) ~= "table" or type(size.width) ~= "number" or type(size.height) ~= "number" then
                        return
                    end

                    local border = self._opts.border or {}
                    local wrap = self._opts.win_options and self._opts.win_options.wrap and #self._messages > 0
                    local pos = neopane.clamp_to_win(curwin, size.width, self:height(), {
                        border = border.style,
                        padding = border.padding,
                        min_height = size.min_height,
                        max_height = size.max_height,
                        wrap_height = wrap and function(w)
                            local total = 0
                            for _, m in ipairs(self._messages) do
                                for _, l in ipairs(m._lines or {}) do
                                    total = total + math.max(1, math.ceil(l:width() / w))
                                end
                            end
                            return total
                        end or nil,
                    })

                    -- Complex nui borders (any border with padding or text) shift
                    -- their outer window by -floor(size_delta / 2 + 0.5).
                    local is_complex = border.padding ~= nil or border.text ~= nil
                    local shift_col = is_complex and math.floor(pos.delta_w / 2 + 0.5) or 0
                    local shift_row = is_complex and math.floor(pos.delta_h / 2 + 0.5) or 0

                    self._opts.anchor = "NW"
                    self._opts.relative = { type = "win", winid = curwin }
                    self._opts.size.width = pos.width
                    self._opts.size.height = pos.height
                    self._opts.position = {
                        row = pos.row + shift_row,
                        col = pos.col + shift_col,
                    }
                end

                function Scrollbar:update()
                    if not vim.api.nvim_win_is_valid(self.winnr) then
                        return self:hide()
                    end

                    local pad = self.opts.padding or {}
                    local pad_t = pad.top or 0
                    local pad_b = pad.bottom or 0
                    local pad_r = pad.right or 0
                    local win_w = vim.api.nvim_win_get_width(self.winnr)
                    local win_h = vim.api.nvim_win_get_height(self.winnr)
                    local total_h = win_h + pad_t + pad_b
                    local buf_height = Util.nui.win_buf_height(self.winnr)

                    if self.opts.autohide and total_h >= buf_height then
                        self:hide()
                        return
                    elseif not self.visible then
                        self:show()
                        return
                    end

                    if
                        not (
                            self.bar
                            and self.thumb
                            and vim.api.nvim_win_is_valid(self.bar.winnr)
                            and vim.api.nvim_win_is_valid(self.thumb.winnr)
                        )
                    then
                        self:hide()
                        self:show()
                        return
                    end

                    local zindex = vim.api.nvim_win_get_config(self.winnr).zindex or 50
                    local col = math.max(0, win_w + pad_r - 1)
                    local row = pad_t > 0 and -pad_t or 0

                    Util.win_apply_config(self.bar.winnr, {
                        relative = "win",
                        win = self.winnr,
                        anchor = "NW",
                        height = total_h,
                        width = 1,
                        col = col,
                        row = row,
                        zindex = zindex + 1,
                    })

                    local thumb_height = math.min(
                        total_h,
                        math.max(1, math.floor(total_h * total_h / math.max(1, buf_height) + 0.5))
                    )
                    local view = vim.api.nvim_win_call(self.winnr, vim.fn.winsaveview)
                    local denom = math.max(1, buf_height - total_h + 1)
                    local pct = math.min(math.max(0, view.topline / denom), 1)
                    local thumb_offset = math.floor(pct * (total_h - thumb_height) + 0.5)

                    Util.win_apply_config(self.thumb.winnr, {
                        relative = "win",
                        win = self.winnr,
                        anchor = "NW",
                        width = 1,
                        height = thumb_height,
                        row = row + thumb_offset,
                        col = col,
                        zindex = zindex + 2,
                    })
                end
            end
        end,
    },

    -- Statusline
    {
        "nvim-lualine/lualine.nvim",
        event = "VeryLazy",
        opts = function()
            return {
                options = {
                    theme = "ayu_mirage",
                    component_separators = "|",
                    section_separators = "",
                    -- neopane rewrites laststatus=3 into laststatus=2 and mirrors the
                    -- current window's statusline into every external split (including
                    -- snacks.explorer). Run per-window statuslines under neopane so
                    -- the explorer sidebar can stay footerless.
                    globalstatus = vim.g.neopane ~= 1,
                    disabled_filetypes = {
                        statusline = { "snacks_layout_box", "snacks_dashboard" },
                    },
                },
                sections = {
                    lualine_a = { "mode" },
                    lualine_b = { "branch", "diff", "diagnostics" },
                    lualine_c = { { "filename", path = 1 } },
                    lualine_x = { "filetype" },
                    lualine_y = { "progress" },
                    lualine_z = { "location" },
                },
                inactive_sections = {
                    lualine_a = {},
                    lualine_b = {},
                    lualine_c = { { "filename", path = 1 } },
                    lualine_x = { "location" },
                    lualine_y = {},
                    lualine_z = {},
                },
            }
        end,
        config = function(_, opts)
            local lualine = require("lualine")
            lualine.setup(opts)

            -- With globalstatus=false, lualine's tabpage refresh skips every window
            -- where win_gettype(win) == "popup", which includes neopane's external
            -- windows. Drive external windows directly with lualine.statusline()
            -- while keeping disabled filetypes (snacks_layout_box) transparent.
            if vim.g.neopane == 1 then
                local blank_stl = "%#lualine_transparent#"
                local disabled = {}
                for _, ft in ipairs(opts.options.disabled_filetypes.statusline or {}) do
                    disabled[ft] = true
                end

                local function is_disabled(win)
                    local ft = vim.bo[vim.api.nvim_win_get_buf(win)].filetype
                    for _, part in ipairs(vim.split(ft, "%.")) do
                        if disabled[part] then
                            return true
                        end
                    end
                    return false
                end

                local function is_eligible(win)
                    return win
                        and vim.api.nvim_win_is_valid(win)
                        and vim.api.nvim_win_get_config(win).external
                        and not is_disabled(win)
                end

                local hidden_wh = "StatusLine:Normal,StatusLineNC:Normal"
                local last_focus = {}
                local pending = false

                local function strip_hidden_wh(wh)
                    local parts = {}
                    for _, entry in ipairs(vim.split(wh, ",", { trimempty = true })) do
                        if entry ~= "StatusLine:Normal" and entry ~= "StatusLineNC:Normal" then
                            parts[#parts + 1] = entry
                        end
                    end
                    return table.concat(parts, ",")
                end

                local function refresh_external()
                    pending = false
                    local curtab = vim.api.nvim_get_current_tabpage()
                    local curwin = vim.api.nvim_get_current_win()
                    if is_eligible(curwin) then
                        last_focus[curtab] = curwin
                    elseif not is_eligible(last_focus[curtab]) then
                        last_focus[curtab] = nil
                        for _, win in ipairs(vim.api.nvim_tabpage_list_wins(curtab)) do
                            if is_eligible(win) then
                                last_focus[curtab] = win
                                break
                            end
                        end
                    end

                    local focused = last_focus[curtab]
                    local changed = false
                    for _, win in ipairs(vim.api.nvim_tabpage_list_wins(curtab)) do
                        if vim.api.nvim_win_get_config(win).external then
                            local target = blank_stl
                            local wh = vim.api.nvim_get_option_value("winhighlight", { win = win, scope = "local" })
                            if is_disabled(win) then
                                if not wh:find("StatusLineNC:Normal", 1, true) then
                                    local next_wh = (wh ~= "" and (wh .. ",") or "") .. hidden_wh
                                    vim.api.nvim_set_option_value("winhighlight", next_wh, { win = win, scope = "local" })
                                    changed = true
                                end
                            else
                                if wh:find("StatusLineNC:Normal", 1, true) then
                                    vim.api.nvim_set_option_value("winhighlight", strip_hidden_wh(wh), { win = win, scope = "local" })
                                    changed = true
                                end
                                local ok, stl = pcall(vim.api.nvim_win_call, win, function()
                                    return lualine.statusline(win == focused)
                                end)
                                if ok and stl and stl ~= "" then
                                    target = stl
                                end
                            end
                            local cur = vim.api.nvim_get_option_value("statusline", { win = win, scope = "local" })
                            if cur ~= target then
                                vim.api.nvim_set_option_value("statusline", target, { win = win, scope = "local" })
                                changed = true
                            end
                        end
                    end
                    if changed and vim.api.nvim_get_mode().mode == "c" then
                        vim.cmd("redrawstatus")
                    end
                end

                local function schedule_refresh()
                    if pending then
                        return
                    end
                    pending = true
                    vim.schedule(refresh_external)
                end

                local group = vim.api.nvim_create_augroup("neopane_lualine_external", { clear = true })
                vim.api.nvim_create_autocmd({
                    "WinEnter",
                    "BufEnter",
                    "BufWritePost",
                    "SessionLoadPost",
                    "FileChangedShellPost",
                    "VimResized",
                    "FileType",
                    "CursorMoved",
                    "CursorMovedI",
                    "ModeChanged",
                    "DiagnosticChanged",
                    "ColorScheme",
                    "WinClosed",
                }, {
                    group = group,
                    callback = schedule_refresh,
                })

                -- Newly split windows become external asynchronously when neopane
                -- adopts them; populate their statusline (or hide it for disabled
                -- filetypes) immediately on SafeState without scheduling
                -- (scheduling inside SafeState loops).
                vim.api.nvim_create_autocmd("SafeState", {
                    group = group,
                    callback = function()
                        for _, win in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
                            if vim.api.nvim_win_get_config(win).external then
                                if is_disabled(win) then
                                    local wh = vim.api.nvim_get_option_value("winhighlight", { win = win, scope = "local" })
                                    local cur = vim.api.nvim_get_option_value("statusline", { win = win, scope = "local" })
                                    if not wh:find("StatusLineNC:Normal", 1, true) or cur ~= blank_stl then
                                        refresh_external()
                                        return
                                    end
                                else
                                    local cur = vim.api.nvim_get_option_value("statusline", { win = win, scope = "local" })
                                    if cur == "" or cur == blank_stl then
                                        refresh_external()
                                        return
                                    end
                                end
                            end
                        end
                    end,
                })

                vim.api.nvim_create_autocmd("TabClosed", {
                    group = group,
                    callback = function()
                        for tab in pairs(last_focus) do
                            if not vim.api.nvim_tabpage_is_valid(tab) then
                                last_focus[tab] = nil
                            end
                        end
                    end,
                })

                local timer = vim.uv.new_timer()
                timer:start(1000, 1000, vim.schedule_wrap(refresh_external))
                vim.api.nvim_create_autocmd("VimLeavePre", {
                    group = group,
                    callback = function()
                        if not timer:is_closing() then
                            timer:stop()
                            timer:close()
                        end
                    end,
                })

                schedule_refresh()
            end
        end,
    },

    -- Native Markdown rendering in the Neovim buffer
    {
        "MeanderingProgrammer/render-markdown.nvim",
        ft = { "markdown" },
        opts = {},
    },

    -- Browser-based HTML/Markdown preview with live updates
    {
        "brianhuster/live-preview.nvim",
        ft = { "markdown", "html", "svg" },
        cmd = "LivePreview",
        opts = {
            browser = "default",
            dynamic_root = true,
            sync_scroll = true,
            picker = "snacks",
            address = "127.0.0.1",
        },
        config = function(_, opts)
            require("livepreview.config").set(opts)
        end,
        init = function()
            -- Buffer-local so `Space p` only shows up where a preview exists.
            vim.api.nvim_create_autocmd("FileType", {
                pattern = { "markdown", "html", "svg" },
                callback = function(event)
                    vim.keymap.set("n", "<leader>p", "<cmd>LivePreview start<cr>",
                        { buffer = event.buf, desc = "Preview in browser" })
                end,
            })
        end,
    },


    -- Scrollbar indicator
    {
        "dstein64/nvim-scrollview",
        event = "VeryLazy",
        opts = {
            current_only = true,
            winblend = 75,
        },
    },

    -- Styled inline diagnostics with background
    {
        "rachartier/tiny-inline-diagnostic.nvim",
        event = "LspAttach",
        priority = 1000,
        opts = {
            preset = "modern",
            signs = {
                arrow = "",
                up_arrow = "",
            },
            options = {
                enable_on_insert = true,
            },
        },
    },

    -- Keymap hints. Group names are the mnemonic: Space + group + action.
    {
        "folke/which-key.nvim",
        event = "VeryLazy",
        opts = {
            preset = "helix",
            -- Default sort puts groups after every leaf key, which pushes `gr`
            -- below the fold of the `g` popup; lift just that group to the top.
            sort = {
                "local",
                function(item) return item.node.keys == "gr" and 0 or 1 end,
                "order", "group", "alphanum", "mod",
            },
            spec = {
                { "<leader>b", group = "Buffer" },
                { "<leader>c", group = "Code" },
                { "<leader>d", group = "Diagnostics" },
                { "<leader>f", group = "Find" },
                { "<leader>g", group = "Git" },
                { "<leader>h", group = "Harpoon" },
                { "<leader>q", group = "Session" },
                { "[", group = "Prev" },
                { "]", group = "Next" },
                -- Neovim's built-in gr* LSP maps (grn is IncRename, see options.lua)
                { "gr", group = "Go to / refactor" },
                { "grr", desc = "References" },
                { "gri", desc = "Implementation" },
                { "grt", desc = "Type definition" },
                { "gra", desc = "Code action", mode = { "n", "x" } },
                { "grn", desc = "Rename symbol" },
                { "grx", desc = "Run codelens" },
            },
        },
    },
}
