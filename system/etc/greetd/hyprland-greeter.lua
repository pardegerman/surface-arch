-- Minimal Hyprland that only runs the login screen (regreet) for greetd,
-- so the on-screen keyboard and touch gestures work at login too.
-- Started by /etc/greetd/config.toml as the "greeter" user.

hl.monitor({ output = "eDP-1", mode = "preferred", position = "auto", scale = 1.5 })
hl.monitor({ output = "",      mode = "preferred", position = "auto", scale = "auto" })

-- Same cursor as the desktop session
hl.env("XCURSOR_THEME", "capitaine-cursors")
hl.env("XCURSOR_SIZE", "24")

-- No desktop portals at the login screen: regreet (GTK 4) would start
-- xdg-desktop-portal-hyprland, which segfaults when this Hyprland exits
-- after login (a core dump on every boot), and the greeter needs none.
hl.env("GDK_DEBUG", "no-portals")

hl.config({
    input = {
        kb_layout = "se",
    },
    animations = { enabled = false },
    misc = {
        force_default_wallpaper = 0,
        disable_hyprland_logo   = true,
        background_color        = 0x000000,   -- black, as the boot splash
    },
})

-- On-screen keyboard: shown right away when the Type Cover is detached,
-- otherwise hidden. Swipe up from the bottom edge (or Super+K) to show it.
hl.on("hyprland.start", function ()
    hl.exec_cmd("iio-hyprland")
    hl.exec_cmd([[sh -c 'if grep -q "Microsoft Surface Type Cover" /proc/bus/input/devices; then exec wvkbd-mobintl -L 300 --hidden; else exec wvkbd-mobintl -L 300; fi']])
    -- When regreet exits (after a successful login), close this compositor
    -- so greetd can start the real session.
    hl.exec_cmd("sh -c 'regreet; hyprctl dispatch \"hl.dsp.exit()\"'")
end)

hl.bind("SUPER + K", hl.dsp.exec_cmd("pkill --signal RTMIN -x wvkbd-mobintl"))

pcall(hl.plugin.load, "/usr/lib/hyprgrass/libhyprgrass.so")
if hl.plugin.hyprgrass then
    hl.config({ plugin = { hyprgrass = { sensitivity = 4.0, edge_margin = 15 } } })
    hl.plugin.hyprgrass.bind({
        pattern = { kind = "edge", origin = "down", direction = "up" },
        action  = hl.dsp.exec_cmd("pkill --signal USR2 -x wvkbd-mobintl"),
    })
    hl.plugin.hyprgrass.bind({
        pattern = { kind = "swipe", fingers = 3, direction = "down" },
        action  = hl.dsp.exec_cmd("pkill --signal USR1 -x wvkbd-mobintl"),
    })
end
