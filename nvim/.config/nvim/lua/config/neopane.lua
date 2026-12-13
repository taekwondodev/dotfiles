-- Helpers for keeping cursor-relative floats inside their anchor window under
-- neopane, which composites in-pane floats without clamping them to the
-- viewport and reports external splits at (0, 0).

local M = {}

local BORDER_SIZES = {
    none = { 0, 0 },
    shadow = { 1, 1 },
    single = { 2, 2 },
    double = { 2, 2 },
    rounded = { 2, 2 },
    solid = { 2, 2 },
    bold = { 2, 2 },
}

local function non_empty_border_cell(cell)
    if type(cell) == "table" then
        cell = cell[1]
    end
    return type(cell) == "string" and cell ~= ""
end

--- Returns `(delta_w, delta_h)` added around the content area by `border` and
--- optional `padding` (`{ top, right, bottom, left }`).
function M.border_delta(border, padding)
    local b = border
    if b == nil or b == "default" then
        b = vim.o.winborder
    end
    if b == "" then
        b = "none"
    end
    if type(b) == "string" and b:find(",", 1, true) then
        b = vim.split(b, ",")
    end

    local fw, fh = 0, 0
    if type(b) == "string" then
        local sz = BORDER_SIZES[b]
        if sz then
            fw, fh = sz[1], sz[2]
        end
    elseif type(b) == "table" and #b > 0 then
        local function cell(idx)
            return b[((idx - 1) % #b) + 1]
        end
        fh = (non_empty_border_cell(cell(2)) and 1 or 0) + (non_empty_border_cell(cell(6)) and 1 or 0)
        fw = (non_empty_border_cell(cell(4)) and 1 or 0) + (non_empty_border_cell(cell(8)) and 1 or 0)
    end

    local pad = padding or {}
    return fw + (pad.left or 0) + (pad.right or 0), fh + (pad.top or 0) + (pad.bottom or 0)
end

--- Computes an `anchor = "NW"`, `relative = "win"` placement for a float of
--- `(width, height)` inside `curwin`, placed above or below the cursor line
--- and clamped so its outer box (including border/padding) never overflows
--- `curwin`.
---@param curwin integer
---@param width integer
---@param height integer
---@param opts? { border?: any, padding?: table, anchor_bias?: "auto"|"above"|"below", max_height?: integer, min_height?: integer, wrap_height?: fun(w: integer): integer }
function M.clamp_to_win(curwin, width, height, opts)
    opts = opts or {}
    local delta_w, delta_h = M.border_delta(opts.border, opts.padding)
    local win_w = vim.api.nvim_win_get_width(curwin)
    local win_h = vim.api.nvim_win_get_height(curwin)

    local max_inner_w = math.max(1, win_w - delta_w)
    local clamped_w = math.max(1, math.min(width, max_inner_w))

    local content_h = height
    if opts.wrap_height then
        content_h = opts.wrap_height(clamped_w)
    end
    local desired_h = math.max(
        opts.min_height or 1,
        math.min(math.max(1, content_h), opts.max_height or 1000)
    )

    local crow, ccol = vim.api.nvim_win_call(curwin, function()
        return vim.fn.winline() - 1, vim.fn.wincol() - 1
    end)
    local above = math.max(0, crow)
    local below = math.max(0, win_h - 1 - crow)
    local desired_outer_h = desired_h + delta_h
    local bias = opts.anchor_bias or "below"

    local prefer_below
    if bias == "above" then
        prefer_below = desired_outer_h > above and below > above
    elseif bias == "auto" then
        prefer_below = below > above
    else
        prefer_below = desired_outer_h <= below or (desired_outer_h > above and below >= above)
    end

    local outer_row, inner_h
    if prefer_below then
        if desired_outer_h <= below then
            outer_row = crow + 1
            inner_h = desired_h
        elseif below > delta_h then
            outer_row = crow + 1
            inner_h = math.max(1, below - delta_h)
        elseif above > delta_h then
            outer_row = 0
            inner_h = math.max(1, above - delta_h)
        else
            outer_row = 0
            inner_h = math.max(1, math.min(desired_h, math.max(1, win_h - delta_h)))
        end
    else
        if desired_outer_h <= above then
            outer_row = crow - desired_outer_h
            inner_h = desired_h
        elseif above > delta_h then
            outer_row = 0
            inner_h = math.max(1, above - delta_h)
        elseif below > delta_h then
            outer_row = crow + 1
            inner_h = math.max(1, below - delta_h)
        else
            outer_row = 0
            inner_h = math.max(1, math.min(desired_h, math.max(1, win_h - delta_h)))
        end
    end

    local outer_w = clamped_w + delta_w
    local outer_col = math.max(0, math.min(ccol, win_w - outer_w))

    return {
        width = clamped_w,
        height = inner_h,
        row = outer_row,
        col = outer_col,
        delta_w = delta_w,
        delta_h = delta_h,
    }
end

local function buf_wrapped_height(bufnr, width)
    local lines = vim.api.nvim_buf_get_lines(bufnr, 0, -1, false)
    local total = 0
    for _, line in ipairs(lines) do
        total = total + math.max(1, math.ceil(vim.fn.strdisplaywidth(line) / width))
    end
    return math.max(1, total)
end

--- Clamps an existing cursor-relative float `winid` inside `curwin`.
function M.clamp_win(winid, curwin)
    if not (vim.api.nvim_win_is_valid(winid) and vim.api.nvim_win_is_valid(curwin)) or winid == curwin then
        return
    end

    local cfg = vim.api.nvim_win_get_config(winid)
    if cfg.relative == "" or cfg.relative == "editor" then
        return
    end

    local bufnr = vim.api.nvim_win_get_buf(winid)
    local width = vim.api.nvim_win_get_width(winid)
    local height = vim.api.nvim_win_get_height(winid)
    local wrap = vim.wo[winid].wrap

    local pos = M.clamp_to_win(curwin, width, height, {
        border = cfg.border,
        wrap_height = wrap and function(w)
            return buf_wrapped_height(bufnr, w)
        end or nil,
    })

    vim.api.nvim_win_set_config(winid, {
        relative = "win",
        win = curwin,
        anchor = "NW",
        row = pos.row,
        col = pos.col,
        width = pos.width,
        height = pos.height,
    })
end

--- Wraps `vim.lsp.util.make_floating_popup_options` (used by
--- `vim.diagnostic.open_float`, `]d`, `[d`, and built-in LSP previews) so
--- cursor-relative floats stay clamped inside the active window under neopane.
function M.patch_lsp_float()
    if M._lsp_float_patched then
        return
    end
    M._lsp_float_patched = true

    local orig = vim.lsp.util.make_floating_popup_options
    vim.lsp.util.make_floating_popup_options = function(width, height, opts)
        local cfg = orig(width, height, opts)
        if cfg.relative ~= "cursor" then
            return cfg
        end

        local curwin = vim.api.nvim_get_current_win()
        if not vim.api.nvim_win_is_valid(curwin) then
            return cfg
        end

        local pos = M.clamp_to_win(curwin, cfg.width, height, {
            border = cfg.border,
            anchor_bias = opts and opts.anchor_bias or "auto",
            max_height = opts and opts.max_height or nil,
        })

        cfg.relative = "win"
        cfg.win = curwin
        cfg.anchor = "NW"
        cfg.row = pos.row
        cfg.col = pos.col
        cfg.width = pos.width
        cfg.height = pos.height
        return cfg
    end
end

return M
