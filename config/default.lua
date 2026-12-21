-- Конфиг spectedwm по умолчанию.
spectedwm = {
  mod = "Super",
  workspaces = 10,

  keybindings = {
    ["Super+Return"] = "spawn alacritty",
    ["Super+V"] = "toggle-floating",
    ["Super+1"] = "workspace 1",
    ["Super+2"] = "workspace 2",
    ["Super+0"] = "workspace 0",
    ["Super+Shift+Left"] = "focus left",
    ["Super+Shift+Right"] = "focus right",
    ["Super+Shift+Up"] = "focus up",
    ["Super+Shift+Down"] = "focus down",
    ["Super+Shift+Alt+Left"] = "move left",
  },

  autostart = {
    "waybar",
    "alacritty",
  },

  bar = {
    enabled = true,
    position = "top",
    status_command = "waybar",
  },

  decorations = {
    borders = true,
    rounded_corners = true,
    shadows = true,
    floating_titles = false,
  },

  animations = true,

  theme = "dark",
}
