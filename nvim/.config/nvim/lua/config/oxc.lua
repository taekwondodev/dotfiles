local M = {}

M.OXLINT_CONFIGS = { ".oxlintrc.json", ".oxlintrc.jsonc" }
M.OXFMT_CONFIGS = { ".oxfmtrc.json", ".oxfmtrc.jsonc" }

function M.find_root(source, configs)
    return vim.fs.root(source, configs)
end

function M.has_oxfmt_config(dir)
    return M.find_root(dir, M.OXFMT_CONFIGS) ~= nil
end

function M.resolve_bin(dir, name)
    if dir then
        for _, nm in ipairs(vim.fs.find("node_modules", { path = dir, upward = true, limit = math.huge })) do
            local candidate = vim.fs.joinpath(nm, ".bin", name)
            if vim.fn.executable(candidate) == 1 then
                return candidate
            end
        end
    end
    local global = vim.fn.exepath(name)
    if global ~= "" then
        return global
    end
    return nil
end

return M
