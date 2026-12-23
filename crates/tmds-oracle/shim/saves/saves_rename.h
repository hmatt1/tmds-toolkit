/* The C-linkage names of the M8 save glue that another glue defines, or that are plain enough to meet something else at link time.
 * A namespace does not separate C-linkage names (see shim/tracks/tmds_rename.h). Included before any game text is read. Written
 * for tmds-oracle. */
#ifndef TMDS_SAVES_RENAME_H
#define TMDS_SAVES_RENAME_H

#define saveTables tmdsM8_saveTables
#define saveTextBuffer tmdsM8_saveTextBuffer
#define copyString tmdsM8_copyString
#define stringLength tmdsM8_stringLength
#define compareStrings tmdsM8_compareStrings

#endif