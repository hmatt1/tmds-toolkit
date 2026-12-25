@echo off
rem Opens a window in this folder in which tmds can be used. Nothing is installed or changed.
title TMDS toolkit: command line
cd /d "%~dp0"
rem Some computers do not look into the open folder by themselves. This counts for this window only.
set "PATH=%~dp0;%PATH%"
echo This is tmds, the toolkit without a window. What it can do is listed here.
echo.
tmds --help
echo.
echo Type a line and press Enter. For example, without the quotes: "tmds saves show " and
echo then drag a save file into this window. It lists the tracks in it, and changes nothing.
echo.
cmd /k
