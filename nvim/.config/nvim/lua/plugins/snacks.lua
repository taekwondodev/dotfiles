return {
    {
        "folke/snacks.nvim",
        priority = 1000,
        lazy = false,
        opts = {
            dashboard = { enabled = true },
            scroll = { enabled = true },
            bufdelete = { enabled = true },
            explorer = { enabled = true },
            picker = {
                sources = {
                    files = { hidden = true },
                    grep = { hidden = true },
                    grep_word = { hidden = true },
                    explorer = {
                        hidden = true,
                        ignored = true,
                        layout = {
                            preset = "sidebar",
                            preview = { main = true, enabled = false },
                        },
                    },
                },
            },
        },
        config = function(_, opts)
            local snacks = require("snacks")
            snacks.setup(opts)

            -- Resolve file icons by basename instead of full path so extension-less
            -- special filenames (Makefile, Dockerfile, ...) get their devicon instead
            -- of the generic "󰈔 " fallback. nvim-web-devicons keys on extension, so it
            -- misses when handed a full path with no extension.
            local orig_icon = Snacks.util.icon
            Snacks.util.icon = function(name, cat, icon_opts)
                if cat == "file" then
                    name = vim.fs.basename(name)
                end
                return orig_icon(name, cat, icon_opts)
            end

            -- neopane lays out in-pane splits 50/50 and does not model `winfixwidth`
            -- (ADR 0009), stretching the explorer sidebar to half the terminal width.
            -- Restore Snacks' 40-column sidebar width once neopane adopts or resizes it.
            if vim.g.neopane == 1 then
                local sidebar_width = 40
                local group = vim.api.nvim_create_augroup("neopane_snacks_sidebar_width", { clear = true })
                local attempts = {}

                local function restore_sidebar_width(reset)
                    local target = math.min(sidebar_width, math.max(1, vim.o.columns - 10))
                    for _, win in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
                        local buf = vim.api.nvim_win_get_buf(win)
                        local cfg = vim.api.nvim_win_get_config(win)
                        if cfg.external and vim.bo[buf].filetype == "snacks_layout_box" and vim.wo[win].winfixwidth then
                            if reset then
                                attempts[win] = 0
                            end
                            local w = vim.api.nvim_win_get_width(win)
                            if w == target then
                                attempts[win] = 0
                            elseif (attempts[win] or 0) < 3 then
                                attempts[win] = (attempts[win] or 0) + 1
                                vim.api.nvim_win_set_width(win, target)
                            end
                        end
                    end
                end

                vim.api.nvim_create_autocmd("SafeState", {
                    group = group,
                    callback = function()
                        restore_sidebar_width(false)
                    end,
                })
                vim.api.nvim_create_autocmd("VimResized", {
                    group = group,
                    callback = function()
                        restore_sidebar_width(true)
                    end,
                })
                vim.api.nvim_create_autocmd("WinClosed", {
                    group = group,
                    callback = function(ev)
                        attempts[tonumber(ev.match)] = nil
                    end,
                })
            end
        end,
        keys = {
            { "<leader>e",        function() Snacks.explorer() end, desc = "Explorer" },
            { "<D-b>",            function() Snacks.explorer() end, desc = "Explorer", mode = { "n", "i", "v" } },
            -- Find
            { "<leader>ff",       function() Snacks.picker.files() end,       desc = "Files" },
            { "<leader>fg",       function() Snacks.picker.grep() end,        desc = "Grep" },
            { "<leader>fw",       function() Snacks.picker.grep_word() end,   desc = "Word under cursor" },
            { "<leader>fl",       function() Snacks.picker.lines() end,       desc = "Lines in buffer" },
            { "<leader>fs",       function() Snacks.picker.lsp_symbols() end, desc = "Symbols" },
            { "<leader>fh",       function() Snacks.picker.help() end,        desc = "Help" },
            -- Git
            { "<leader>gg",       function() require("config.rex").lazygit() end,      desc = "LazyGit" },
            { "<leader>gl",       function() require("config.rex").lazygit("log") end, desc = "Log" },
        },
    },
}
