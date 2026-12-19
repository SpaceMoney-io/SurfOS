# CI screenshot image only. std VGA has no usable GL, and plasmashell
# stays a black window unless Qt Quick paints in software.
export QT_QPA_PLATFORM=xcb
export QSG_RHI_BACKEND=software
export QT_QUICK_BACKEND=software
export LIBGL_ALWAYS_SOFTWARE=1
export KWIN_COMPOSE=N
unset WAYLAND_DISPLAY
