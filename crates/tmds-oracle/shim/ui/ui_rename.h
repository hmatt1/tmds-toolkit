/* The C-linkage names of the M7 glue's game code that the M5 glue also defines (shim/cars/cars_rename.h renames them for M5; that is
 * undone here). Included before any game text is read. Written for tmds-oracle. */
#ifndef TMDS_UI_RENAME_H
#define TMDS_UI_RENAME_H

#undef raceSetupGetEnvironmentName
#define raceSetupGetEnvironmentName tmdsM7_raceSetupGetEnvironmentName

#endif
