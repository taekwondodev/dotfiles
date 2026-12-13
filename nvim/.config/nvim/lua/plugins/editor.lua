return {
    -- Fast file marking / navigation
    {
        "ThePrimeagen/harpoon",
        branch = "harpoon2",
        dependencies = { "nvim-lua/plenary.nvim" },
        keys = {
            { "<leader>ha", function() require("harpoon"):list():add() end, desc = "Add file" },
            { "<leader>hh", function() require("harpoon").ui:toggle_quick_menu(require("harpoon"):list()) end, desc = "Menu" },
            { "<M-1>", function() require("harpoon"):list():select(1) end },
            { "<M-2>", function() require("harpoon"):list():select(2) end },
            { "<M-3>", function() require("harpoon"):list():select(3) end },
            { "<M-4>", function() require("harpoon"):list():select(4) end },
        },
        config = function()
            require("harpoon"):setup()
        end,
    },

    -- Inline git signs + hunk navigation
    {
        "lewis6991/gitsigns.nvim",
        event = { "BufReadPre", "BufNewFile" },
        opts = {
            signs = {
                add = { text = "▎" },
                change = { text = "▎" },
                delete = { text = "" },
                topdelete = { text = "" },
                changedelete = { text = "▎" },
            },
            on_attach = function(buf)
                local gs = package.loaded.gitsigns
                local map = function(mode, l, r, desc)
                    vim.keymap.set(mode, l, r, { buffer = buf, desc = desc })
                end
                map("n", "]h", gs.next_hunk, "Next hunk")
                map("n", "[h", gs.prev_hunk, "Prev hunk")
                map("n", "<leader>gb", function() gs.blame_line({ full = true }) end, "Blame line")
                map("n", "<leader>gd", gs.diffthis, "Diff file")
                map("n", "<leader>gp", gs.preview_hunk, "Preview hunk")
                map("n", "<leader>gr", gs.reset_hunk, "Reset hunk")
                map("n", "<leader>gR", gs.reset_buffer, "Reset buffer")
            end,
        },
        config = function(_, opts)
            require("gitsigns").setup(opts)

            -- Keep gitsigns preview/blame floats inside the active window under
            -- neopane, which does not clamp cursor-relative floats to the viewport.
            if vim.g.neopane == 1 then
                local popup = require("gitsigns.popup")
                local neopane = require("config.neopane")

                local orig_create = popup.create
                popup.create = function(lines_spec, popts, id)
                    local curwin = vim.api.nvim_get_current_win()
                    local curbuf = vim.api.nvim_get_current_buf()
                    local winid, bufnr = orig_create(lines_spec, popts, id)
                    if winid and (not popts or popts.relative == nil or popts.relative == "cursor") then
                        neopane.clamp_win(winid, curwin)
                        local group = vim.api.nvim_create_augroup("neopane_gitsigns_popup_" .. winid, { clear = true })
                        vim.api.nvim_create_autocmd("WinScrolled", {
                            group = group,
                            buffer = curbuf,
                            callback = function()
                                if
                                    vim.api.nvim_win_is_valid(winid)
                                    and vim.api.nvim_win_is_valid(curwin)
                                    and vim.api.nvim_get_current_win() == curwin
                                then
                                    neopane.clamp_win(winid, curwin)
                                end
                            end,
                        })
                        vim.api.nvim_create_autocmd("WinClosed", {
                            group = group,
                            pattern = tostring(winid),
                            callback = function()
                                pcall(vim.api.nvim_del_augroup_by_id, group)
                            end,
                        })
                    end
                    return winid, bufnr
                end

                local orig_update = popup.update
                popup.update = function(winid, bufnr, lines_spec, popts)
                    orig_update(winid, bufnr, lines_spec, popts)
                    if winid and vim.api.nvim_win_is_valid(winid) then
                        local cfg = vim.api.nvim_win_get_config(winid)
                        if cfg.relative == "win" and cfg.win then
                            neopane.clamp_win(winid, cfg.win)
                        end
                    end
                end
            end
        end,
    },

    -- Visual undo history
    {
        "mbbill/undotree",
        keys = {
            { "<leader>u", "<cmd>UndotreeToggle<cr>", desc = "Undo tree" },
        },
    },

    -- Jump anywhere with s + 2 chars
    {
        "folke/flash.nvim",
        event = "VeryLazy",
        opts = {},
        keys = {
            { "s", mode = { "n", "x", "o" }, function() require("flash").jump() end, desc = "Flash" },
            { "S", mode = { "n", "x", "o" }, function() require("flash").treesitter() end, desc = "Flash Treesitter" },
        },
    },

    -- Highlight and navigate TODO/FIXME/HACK comments
    {
        "folke/todo-comments.nvim",
        dependencies = { "nvim-lua/plenary.nvim" },
        event = { "BufReadPre", "BufNewFile" },
        opts = {},
        keys = {
            { "]t", function() require("todo-comments").jump_next() end, desc = "Next todo" },
            { "[t", function() require("todo-comments").jump_prev() end, desc = "Prev todo" },
            { "<leader>dt", "<cmd>TodoTrouble<cr>", desc = "Todos" },
        },
    },

    -- Session save/restore per directory
    {
        "folke/persistence.nvim",
        event = "BufReadPre",
        opts = {},
        keys = {
            { "<leader>qs", function() require("persistence").load() end, desc = "Restore session" },
            { "<leader>ql", function() require("persistence").load({ last = true }) end, desc = "Restore last session" },
        },
    },

    -- Diagnostics panel
    {
        "folke/trouble.nvim",
        cmd = "Trouble",
        keys = {
            { "<leader>dw", "<cmd>Trouble diagnostics toggle<cr>", desc = "Workspace" },
        },
        opts = {},
    },
}
