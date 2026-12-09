-- Lint diagnostics and code actions from oxlint, active only in projects
-- with an .oxlintrc.json / .oxlintrc.jsonc config.
local oxc = require("config.oxc")

return {
    cmd = function(dispatchers, config)
        local bin = oxc.resolve_bin(config.root_dir, "oxlint") or "oxlint"
        return vim.lsp.rpc.start({ bin, "--lsp" }, dispatchers, {
            cwd = config.cmd_cwd or config.root_dir,
            env = config.cmd_env,
        })
    end,
    filetypes = {
        "javascript",
        "javascriptreact",
        "typescript",
        "typescriptreact",
    },
    root_dir = function(bufnr, on_dir)
        local root = oxc.find_root(bufnr, oxc.OXLINT_CONFIGS)
        if root and oxc.resolve_bin(root, "oxlint") then
            on_dir(root)
        end
    end,
}
