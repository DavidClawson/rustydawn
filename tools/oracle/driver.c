/*
 * rustydawn oracle driver.
 *
 * Loads the Remastered Collection's TiberianDawn.dll (32-bit, from the
 * user's own install), starts a single-player scenario through the DLL's
 * GlyphX interface, advances it tick by tick and prints the state of every
 * object after each tick. The output is the reference that td-sim is
 * diffed against.
 *
 * Build: tools/oracle/build.sh   (needs i686-w64-mingw32-gcc)
 * Run:   tools/oracle/run.sh     (runs it under Wine)
 *
 * The struct layouts below mirror DLLInterface.h (CNC_DLL_API_VERSION 0x102)
 * from EA's GPLv3 source release; they are packed to 1 byte as in the
 * original.
 */
#include <windows.h>
#include <ctype.h>
#include <fcntl.h>
#include <io.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#pragma pack(push, 1)
typedef struct {
    int X, Y, X1, Y1, Frame;
    unsigned char Color;
} CNCObjectLineStruct;

#define MAX_HOUSES 32
typedef struct {
    void *CNCInternalObjectPointer;
    char TypeName[16];
    char AssetName[16];
    int Type;
    int ID;
    int BaseObjectID;
    int BaseObjectType;
    int PositionX, PositionY, Width, Height, Altitude, SortOrder, Scale, DrawFlags;
    short MaxStrength;
    short Strength;
    unsigned short ShapeIndex;
    unsigned short CellX, CellY;
    unsigned short CenterCoordX, CenterCoordY;
    short SimLeptonX, SimLeptonY;
    unsigned char DimensionX, DimensionY, Rotation, MaxSpeed;
    char Owner, RemapColor, SubObject;
    unsigned char IsSelectable;
    unsigned int IsSelectedMask;
    unsigned char IsRepairing, IsDumping, IsTheaterSpecific;
    unsigned int FlashingFlags;
    unsigned char Cloak;
    unsigned char CanRepair, CanDemolish, CanDemolishUnit;
    short OccupyList[36];
    int OccupyListLength;
    int Pips[18];
    int NumPips, MaxPips;
    CNCObjectLineStruct Lines[3];
    int NumLines;
    unsigned char RecentlyCreated, IsALoaner, IsFactory, IsPrimaryFactory, IsDeployable, IsAntiGround,
        IsAntiAircraft, IsSubSurface, IsNominal, IsDog, IsIronCurtain, IsInFormation;
    unsigned char CanMove[MAX_HOUSES], CanFire[MAX_HOUSES];
    unsigned char CanDeploy, CanHarvest, CanPlaceBombs, IsFixedWingedAircraft, IsFake;
    unsigned char ControlGroup;
    unsigned int VisibleFlags, SpiedByFlags;
    char ProductionAssetName[16];
    const char *OverrideDisplayName;
    unsigned char ActionWithSelected[MAX_HOUSES];
} CNCObjectStruct;

typedef struct {
    int Count;
    CNCObjectStruct Objects[1];
} CNCObjectListStruct;

typedef struct {
    char ShadowIndex;
    unsigned char IsVisible, IsMapped, IsJamming;
} CNCShroudEntryStruct;

typedef struct {
    int Count;
    CNCShroudEntryStruct Entries[1];
} CNCShroudStruct;
#pragma pack(pop)

enum { GAME_STATE_STATIC_MAP = 1, GAME_STATE_LAYERS = 3, GAME_STATE_SHROUD = 6 };
#define MAP_ROW 130
static const char *const TYPE_NAMES[] = {"?", "INF", "UNIT", "AIR", "BLDG", "TERR", "ANIM", "BULL", "OVL", "SMDG"};

typedef void(__cdecl *EventCallback)(const void *event);
typedef unsigned int(__cdecl *VersionFn)(unsigned int);
typedef void(__cdecl *AddModPathFn)(const char *);
typedef void(__cdecl *InitFn)(const char *, EventCallback);
typedef bool(__cdecl *StartFn)(int, int, int, int, const char *, const char *, const char *, int, const char *);
typedef bool(__cdecl *StartCustomFn)(const char *, const char *, const char *, int, bool);
typedef bool(__cdecl *AdvanceFn)(uint64_t);
typedef bool(__cdecl *StateFn)(int, uint64_t, unsigned char *, unsigned int);
typedef bool(__cdecl *SelectFn)(uint64_t, int, int);
typedef void(__cdecl *ClearSelectionFn)(uint64_t);
typedef void(__cdecl *UnitRequestFn)(int, uint64_t);
typedef void(__cdecl *InputFn)(int, unsigned char, uint64_t, int, int, int, int);
typedef void(__cdecl *SidebarFn)(int, uint64_t, int, int, short, short);
typedef void(__cdecl *StructureFn)(int, uint64_t, int);

/* DLLInterface.h InputRequestEnum. */
enum {
    INPUT_REQUEST_SELL_AT_POSITION = 7,
    INPUT_REQUEST_COMMAND_AT_POSITION = 9,
    INPUT_REQUEST_SPECIAL_KEYS = 10
};
/* DLLInterface.h INPUT_SPECIAL_KEY_CTRL. */
enum { INPUT_SPECIAL_KEY_CTRL = 1 };
/* DLLInterface.h StructureRequestEnum. */
enum { INPUT_STRUCTURE_REPAIR = 2, INPUT_STRUCTURE_SELL = 4 };

/* DLLInterface.h DllObjectTypeEnum and UnitRequestEnum. */
enum { DLL_INFANTRY = 1, DLL_UNIT = 2, DLL_AIRCRAFT = 3, DLL_BUILDING = 4 };
enum { INPUT_UNIT_SCATTER = 1, INPUT_UNIT_GUARD_MODE = 4, INPUT_UNIT_STOP = 5 };
/* SidebarRequestEnum (DLLInterface.h) and RTTIType's *TYPE values (DEFINES.H). */
enum {
    SIDEBAR_REQUEST_START_CONSTRUCTION = 0,
    SIDEBAR_REQUEST_HOLD_CONSTRUCTION = 1,
    SIDEBAR_REQUEST_CANCEL_CONSTRUCTION = 2,
    SIDEBAR_REQUEST_START_PLACEMENT = 3,
    SIDEBAR_REQUEST_PLACE = 4
};
enum { RTTI_INFANTRYTYPE = 2, RTTI_UNITTYPE = 4, RTTI_AIRCRAFTTYPE = 6, RTTI_BUILDINGTYPE = 8 };

/*
 * A command log, as td_sim::command::CommandLog reads it: each line is the
 * number of ticks run, then a command. Commands are given between ticks, after
 * that tick's state is printed, through the same DLL calls the Remaster's
 * interface makes.
 */
typedef struct {
    int tick;
    char verb[16];
    int kind; /* DllObjectTypeEnum, for select; RTTIType, for the sidebar */
    int id;
    int cell; /* for place */
} Command;

static Command *commands;
static int command_count;

static int read_commands(const char *path)
{
    FILE *f = fopen(path, "r");
    if (!f) {
        fprintf(stderr, "can't open %s\n", path);
        return 0;
    }
    char line[256];
    int number = 0;
    int capacity = 0;
    while (fgets(line, sizeof line, f)) {
        number++;
        char *p = line;
        while (*p == ' ' || *p == '\t') {
            p++;
        }
        if (*p == '#' || *p == '\n' || *p == '\r' || *p == 0) {
            continue;
        }
        Command c = {0};
        char kind[16] = "";
        int fields = sscanf(p, "%d %15s %15s %d", &c.tick, c.verb, kind, &c.id);
        int ok = fields >= 2;
        if (ok && strcmp(c.verb, "move") == 0) {
            /* move CELL: a left click on the cell's centre. */
            ok = sscanf(p, "%d %15s %d", &c.tick, c.verb, &c.id) == 3;
        } else if (ok && strcmp(c.verb, "fire") == 0 && fields == 3) {
            /* fire CELL: Ctrl and a left click on the cell's centre. */
            ok = sscanf(p, "%d %15s %d", &c.tick, c.verb, &c.id) == 3;
        } else if (ok && (strcmp(c.verb, "select") == 0 || strcmp(c.verb, "click") == 0 ||
                          strcmp(c.verb, "fire") == 0)) {
            /* select|click KIND ID, and fire KIND ID (Ctrl and a click). */
            ok = fields == 4;
            c.kind = strcmp(kind, "infantry") == 0   ? DLL_INFANTRY
                     : strcmp(kind, "unit") == 0     ? DLL_UNIT
                     : strcmp(kind, "aircraft") == 0 ? DLL_AIRCRAFT
                     : strcmp(kind, "building") == 0 ? DLL_BUILDING
                                                     : 0;
            ok = ok && c.kind != 0;
        } else if (ok && (strcmp(c.verb, "repair") == 0 || strcmp(c.verb, "sell") == 0)) {
            /* repair building ID, sell building ID, sell wall CELL. */
            ok = fields == 4 && (strcmp(kind, "building") == 0 ||
                                 (strcmp(c.verb, "sell") == 0 && strcmp(kind, "wall") == 0));
            c.kind = strcmp(kind, "wall") == 0 ? 0 : DLL_BUILDING;
        } else if (ok && (strcmp(c.verb, "build") == 0 || strcmp(c.verb, "hold") == 0 ||
                          strcmp(c.verb, "cancel") == 0 || strcmp(c.verb, "placing") == 0 ||
                          strcmp(c.verb, "place") == 0)) {
            /* build|hold|cancel|placing KIND TYPE, place building TYPE CELL. */
            c.kind = strcmp(kind, "infantry") == 0   ? RTTI_INFANTRYTYPE
                     : strcmp(kind, "unit") == 0     ? RTTI_UNITTYPE
                     : strcmp(kind, "aircraft") == 0 ? RTTI_AIRCRAFTTYPE
                     : strcmp(kind, "building") == 0 ? RTTI_BUILDINGTYPE
                                                     : 0;
            if (strcmp(c.verb, "place") == 0) {
                ok = sscanf(p, "%d %15s %15s %d %d", &c.tick, c.verb, kind, &c.id, &c.cell) == 5 &&
                     c.kind == RTTI_BUILDINGTYPE;
            } else {
                ok = fields == 4 && c.kind != 0;
            }
        } else if (ok) {
            ok = fields == 2 && (strcmp(c.verb, "clear") == 0 || strcmp(c.verb, "guard") == 0 ||
                                 strcmp(c.verb, "stop") == 0 || strcmp(c.verb, "scatter") == 0);
        }
        if (!ok) {
            fprintf(stderr, "%s line %d: can't read: %s", path, number, line);
            fclose(f);
            return 0;
        }
        if (command_count == capacity) {
            capacity = capacity ? capacity * 2 : 64;
            commands = (Command *)realloc(commands, capacity * sizeof(Command));
        }
        commands[command_count++] = c;
    }
    fclose(f);
    return 1;
}

/*
 * --sounds: the game's sound and speech events, as `# sound TICK NAME X Y`
 * (X and Y in world pixels, -1 for a sound with no place) and
 * `# speech TICK NAME`. EventCallbackStruct (DLLInterface.h): the type at 0,
 * an __int64 at 4 (packed), then the union at 12.
 */
static int show_sounds = 0;
static int event_tick = 0;
static void __cdecl on_event(const void *event)
{
    if (!show_sounds) {
        return;
    }
    const unsigned char *e = (const unsigned char *)event;
    int type = *(const int *)e;
    const int *u = (const int *)(e + 12);
    if (type == 0) { /* CALLBACK_EVENT_SOUND_EFFECT */
        char name[17];
        memcpy(name, e + 12 + 20, 16);
        name[16] = 0;
        printf("# sound %d %s %d %d\n", event_tick, name, u[2], u[3]);
    } else if (type == 1) { /* CALLBACK_EVENT_SPEECH */
        char name[17];
        memcpy(name, e + 12 + 8, 16);
        name[16] = 0;
        printf("# speech %d %s\n", event_tick, name);
    }
}

/*
 * Wall-clock time must not leak into the simulation. Replace the DLL's
 * imports of the system clocks with a counter that advances one
 * millisecond per call, so two runs see identical "time".
 */
static DWORD fake_ms = 0;
static DWORD WINAPI fake_time(void) { return ++fake_ms; }
static BOOL WINAPI fake_perf_counter(LARGE_INTEGER *count)
{
    count->QuadPart = ++fake_ms;
    return TRUE;
}

/* The DLL can raise blocking message boxes (e.g. a low-disk warning); log and accept them. */
static int WINAPI fake_message_box(HWND window, LPCSTR text, LPCSTR caption, UINT type)
{
    (void)window;
    (void)type;
    fprintf(stderr, "oracle: message box [%s] %s\n", caption ? caption : "", text ? text : "");
    return IDYES;
}

static int patch_import(HMODULE module, const char *function, void *replacement)
{
    unsigned char *base = (unsigned char *)module;
    IMAGE_NT_HEADERS *nt = (IMAGE_NT_HEADERS *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    IMAGE_DATA_DIRECTORY dir = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT];
    int patched = 0;
    for (IMAGE_IMPORT_DESCRIPTOR *imp = (IMAGE_IMPORT_DESCRIPTOR *)(base + dir.VirtualAddress); imp->Name; imp++) {
        IMAGE_THUNK_DATA *names = (IMAGE_THUNK_DATA *)(base + imp->OriginalFirstThunk);
        IMAGE_THUNK_DATA *addrs = (IMAGE_THUNK_DATA *)(base + imp->FirstThunk);
        for (; names->u1.AddressOfData; names++, addrs++) {
            if (names->u1.Ordinal & IMAGE_ORDINAL_FLAG) {
                continue;
            }
            IMAGE_IMPORT_BY_NAME *by_name = (IMAGE_IMPORT_BY_NAME *)(base + names->u1.AddressOfData);
            if (strcmp((const char *)by_name->Name, function) == 0) {
                DWORD old;
                VirtualProtect(&addrs->u1.Function, sizeof(void *), PAGE_READWRITE, &old);
                addrs->u1.Function = (DWORD)(uintptr_t)replacement;
                VirtualProtect(&addrs->u1.Function, sizeof(void *), old, &old);
                patched++;
            }
        }
    }
    return patched;
}

/*
 * The game's random numbers. Random_Pick goes through the C runtime's rand()
 * (WIN32LIB/IRANDOM.CPP IRandom), which the DLL links statically, and
 * Sim_Random_Pick through the 256-byte table in RAND.CPP. Neither is
 * exported, so both are found by their code bytes:
 *
 *  - rand() is replaced with a jump to oracle_rand below, the same MSVC
 *    generator with the same starting state (1), whose state and call count
 *    we can then print. srand() is replaced likewise.
 *  - Sim_Random is inlined into Sim_IRandom, which reads the table through
 *    "mov eax, [SimRandIndex]; movzx eax, byte [eax + table]"; finding the
 *    table's bytes gives that instruction, and the instruction gives the
 *    address of SimRandIndex.
 */
static uint32_t rand_state = 1;
static uint32_t rand_calls = 0;
static int trace_rand = 0;
static uintptr_t dll_base = 0;
static int __cdecl oracle_rand(void)
{
    rand_calls++;
    if (trace_rand) {
        /* Return addresses inside the DLL, as RVAs, innermost first. */
        void *frames[8];
        USHORT n = RtlCaptureStackBackTrace(1, 8, frames, NULL);
        fprintf(stderr, "oracle: rand #%u from", (unsigned)rand_calls);
        for (USHORT i = 0; i < n; i++) {
            fprintf(stderr, " %lx", (unsigned long)((uintptr_t)frames[i] - dll_base));
        }
        fprintf(stderr, "\n");
    }
    rand_state = rand_state * 214013u + 2531011u;
    return (int)((rand_state >> 16) & 0x7fff);
}
static void __cdecl oracle_srand(unsigned int seed) { rand_state = seed; }
static volatile int *sim_rand_index = NULL;

static unsigned char *find_bytes(unsigned char *from, unsigned char *to, const unsigned char *pattern, size_t len)
{
    for (unsigned char *p = from; p + len <= to; p++) {
        if (memcmp(p, pattern, len) == 0) {
            return p;
        }
    }
    return NULL;
}

static void write_jump(unsigned char *at, void *target)
{
    DWORD old;
    VirtualProtect(at, 5, PAGE_EXECUTE_READWRITE, &old);
    at[0] = 0xE9;
    int32_t rel = (int32_t)((uintptr_t)target - ((uintptr_t)at + 5));
    memcpy(at + 1, &rel, 4);
    VirtualProtect(at, 5, old, &old);
    FlushInstructionCache(GetCurrentProcess(), at, 5);
}

/* Returns 0 on success, or a message naming what could not be found. */
static const char *hook_random(HMODULE module)
{
    unsigned char *base = (unsigned char *)module;
    IMAGE_NT_HEADERS *nt = (IMAGE_NT_HEADERS *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    unsigned char *end = base + nt->OptionalHeader.SizeOfImage;

    /* rand: call __acrt_getptd; imul ecx,[eax+18h],343FDh; add ecx,269EC3h; mov [eax+18h],ecx */
    static const unsigned char lcg[] = {0x69, 0x48, 0x18, 0xFD, 0x43, 0x03, 0x00, 0x81,
                                        0xC1, 0xC3, 0x9E, 0x26, 0x00, 0x89, 0x48, 0x18};
    unsigned char *body = find_bytes(base, end, lcg, sizeof(lcg));
    if (!body || body[-5] != 0xE8 || find_bytes(body + 1, end, lcg, sizeof(lcg))) {
        return "rand() not found exactly once";
    }
    /* srand follows: mov edi,edi; push ebp; mov ebp,esp; call __acrt_getptd; mov ecx,[ebp+8]; mov [eax+18h],ecx */
    static const unsigned char seed_store[] = {0x8B, 0x4D, 0x08, 0x89, 0x48, 0x18};
    unsigned char *store = find_bytes(body, body + 64, seed_store, sizeof(seed_store));
    if (!store || store[-10] != 0x8B || store[-9] != 0xFF || store[-5] != 0xE8) {
        return "srand() not found after rand()";
    }
    write_jump(body - 5, (void *)oracle_rand);
    write_jump(store - 10, (void *)oracle_srand);

    static const unsigned char table[] = {0x47, 0xCE, 0xC6, 0x6E, 0xD7, 0x9F, 0x98, 0x29,
                                          0x92, 0x0C, 0x74, 0xA2, 0x65, 0x20, 0x4B, 0x4F};
    unsigned char *values = find_bytes(base, end, table, sizeof(table));
    if (!values) {
        return "the Sim_Random table not found";
    }
    unsigned char lookup[7] = {0x0F, 0xB6, 0x80};
    uint32_t address = (uint32_t)(uintptr_t)values;
    memcpy(lookup + 3, &address, 4);
    unsigned char *read = find_bytes(base, end, lookup, sizeof(lookup));
    if (!read || read[-5] != 0xA1) {
        return "the Sim_Random table lookup not found";
    }
    uint32_t index_address;
    memcpy(&index_address, read - 4, 4);
    sim_rand_index = (volatile int *)(uintptr_t)index_address;
    return NULL;
}

/* FNV-1a, folded over every value printed for a tick. */
static uint64_t fnv = 0;
static void fnv_bytes(const void *data, size_t len)
{
    const unsigned char *p = (const unsigned char *)data;
    for (size_t i = 0; i < len; i++) {
        fnv = (fnv ^ p[i]) * 0x100000001b3ull;
    }
}

static void usage(void)
{
    fprintf(stderr,
            "usage: oracle.exe DLL CONTENT_DIR SCENARIO TICKS [--objects] [--every N] [--shroud]\n"
            "                  [--commands FILE] [--dump KIND ID BYTES] [--sounds]\n"
            "  DLL          path to TiberianDawn.dll\n"
            "  CONTENT_DIR  folder with the classic MIX files (e.g. ...\\TIBERIAN_DAWN\\CD1\\)\n"
            "  SCENARIO     a campaign scenario, e.g. SCG01EA (GDI), SCB05EA (Nod), SCJ01EA,\n"
            "               or a path to a scenario .INI file\n"
            "  TICKS        number of game ticks to run\n"
            "  --objects    print every object, not just the digest\n"
            "  --every N    only read and print the state every N ticks (and the last)\n"
            "  --shroud     draw the player's shroud: # mapped, a-l shadow icon 0-11, . neither\n"
            "  --commands   a command log (td_sim::command): lines of `TICKS COMMAND`, e.g.\n"
            "               `30 select unit 0`, `30 guard`, `60 stop`, `61 clear`, `90 scatter`, `90 move 1428`, `95 click unit 3`,\n"
            "               `99 fire 1430`, `99 fire unit 3` (Ctrl and a click);\n"
            "               and the sidebar's: `100 build infantry 0` (KIND TYPE), `hold`, `cancel`, `placing building 14`,\n"
            "               `place building 14 1500` (TYPE CELL); `repair building 3`, `sell building 3`,\n"
            "               `sell wall 1500` (CELL)\n"
            "  --dump       with each printed tick, the first BYTES bytes of one object's memory in\n"
            "               the game (KIND as listed: INF, UNIT, AIR, BLDG), for finding fields that\n"
            "               the export doesn't show\n"
            "  --sounds     print the game's sound and speech events: `# sound TICK NAME X Y`\n"
            "               (world pixels, -1 for none) and `# speech TICK NAME`\n");
}

int main(int argc, char **argv)
{
    if (argc < 5) {
        usage();
        return 2;
    }
    const char *dll_path = argv[1];
    const char *content = argv[2];
    const char *name = argv[3];
    int ticks = atoi(argv[4]);
    int objects = 0;
    int every = 1;
    int show_shroud = 0;
    int dump_kind = -1, dump_id = 0, dump_bytes = 0;
    for (int i = 5; i < argc; i++) {
        if (strcmp(argv[i], "--objects") == 0) {
            objects = 1;
        } else if (strcmp(argv[i], "--sounds") == 0) {
            show_sounds = 1;
        } else if (strcmp(argv[i], "--shroud") == 0) {
            show_shroud = 1;
        } else if (strcmp(argv[i], "--dump") == 0 && i + 3 < argc) {
            for (int k = 0; k < 10; k++) {
                if (strcmp(argv[i + 1], TYPE_NAMES[k]) == 0) {
                    dump_kind = k;
                }
            }
            dump_id = atoi(argv[i + 2]);
            dump_bytes = atoi(argv[i + 3]);
            i += 3;
            if (dump_kind < 1 || dump_bytes < 1) {
                usage();
                return 2;
            }
        } else if (strcmp(argv[i], "--every") == 0 && i + 1 < argc) {
            every = atoi(argv[++i]);
        } else if (strcmp(argv[i], "--commands") == 0 && i + 1 < argc) {
            if (!read_commands(argv[++i])) {
                return 2;
            }
        } else {
            usage();
            return 2;
        }
    }
    if (every < 1) {
        every = 1;
    }

    /*
     * Either a campaign scenario, SC<player><number><E|W><variation> as
     * Set_Scenario_Name (INI.CPP) builds it, or a path to a scenario's .INI
     * file (with its .BIN beside it, if it has one).
     */
    char custom_dir[1024] = "";
    char custom_name[64] = "";
    size_t name_len = strlen(name);
    int custom = name_len > 4 && _stricmp(name + name_len - 4, ".INI") == 0;
    const char *faction = "GDI";
    int scenario = 0, direction = 0, variation = 0;
    if (custom) {
        const char *slash = strrchr(name, '\\');
        const char *fslash = strrchr(name, '/');
        if (!slash || (fslash && fslash > slash)) {
            slash = fslash;
        }
        const char *base = slash ? slash + 1 : name;
        size_t dir_len = (size_t)(base - name);
        size_t base_len = strlen(base) - 4;
        if (dir_len >= sizeof(custom_dir) || base_len >= sizeof(custom_name)) {
            fprintf(stderr, "scenario path too long\n");
            return 2;
        }
        memcpy(custom_dir, name, dir_len);
        custom_dir[dir_len] = 0;
        memcpy(custom_name, base, base_len);
        custom_name[base_len] = 0;
    } else {
        if (name_len != 7 || _strnicmp(name, "SC", 2) != 0) {
            fprintf(stderr, "scenario must look like SCG01EA or be a path to an .INI file\n");
            return 2;
        }
        switch (toupper((unsigned char)name[2])) {
        case 'G':
            faction = "GDI";
            break;
        case 'B':
            faction = "NOD";
            break;
        case 'J':
            faction = "Jurassic";
            break;
        default:
            fprintf(stderr, "only campaign scenarios (SCG, SCB, SCJ) are supported\n");
            return 2;
        }
        scenario = (name[3] - '0') * 10 + (name[4] - '0');
        direction = toupper((unsigned char)name[5]) == 'W' ? 1 : 0;
        variation = toupper((unsigned char)name[6]) - 'A';
    }

    /* Keep the digest output byte-identical to td-headless's (no CRLF). */
    _setmode(_fileno(stdout), _O_BINARY);
    setvbuf(stderr, NULL, _IONBF, 0);

    HMODULE dll = LoadLibraryA(dll_path);
    if (!dll) {
        fprintf(stderr, "LoadLibrary(%s) failed: %lu\n", dll_path, GetLastError());
        return 1;
    }
    patch_import(dll, "MessageBoxA", fake_message_box);
    dll_base = (uintptr_t)dll;
    trace_rand = getenv("ORACLE_TRACE_RAND") != NULL;
    const char *missing = hook_random(dll);
    if (missing) {
        fprintf(stderr, "oracle: %s; this DLL build is not supported\n", missing);
        return 1;
    }
    int hooks = 0;
    if (!getenv("ORACLE_REAL_CLOCK")) {
        hooks = patch_import(dll, "timeGetTime", fake_time) + patch_import(dll, "GetTickCount", fake_time) +
                patch_import(dll, "QueryPerformanceCounter", fake_perf_counter);
    }

    VersionFn version = (VersionFn)GetProcAddress(dll, "CNC_Version");
    AddModPathFn add_mod_path = (AddModPathFn)GetProcAddress(dll, "CNC_Add_Mod_Path");
    InitFn init = (InitFn)GetProcAddress(dll, "CNC_Init");
    StartFn start = (StartFn)GetProcAddress(dll, "CNC_Start_Instance_Variation");
    StartCustomFn start_custom = (StartCustomFn)GetProcAddress(dll, "CNC_Start_Custom_Instance");
    AdvanceFn advance = (AdvanceFn)GetProcAddress(dll, "CNC_Advance_Instance");
    StateFn state = (StateFn)GetProcAddress(dll, "CNC_Get_Game_State");
    SelectFn select_object = (SelectFn)GetProcAddress(dll, "CNC_Select_Object");
    ClearSelectionFn clear_selection = (ClearSelectionFn)GetProcAddress(dll, "CNC_Clear_Object_Selection");
    UnitRequestFn unit_request = (UnitRequestFn)GetProcAddress(dll, "CNC_Handle_Unit_Request");
    InputFn input = (InputFn)GetProcAddress(dll, "CNC_Handle_Input");
    SidebarFn sidebar = (SidebarFn)GetProcAddress(dll, "CNC_Handle_Sidebar_Request");
    StructureFn structure = (StructureFn)GetProcAddress(dll, "CNC_Handle_Structure_Request");
    if (!version || !add_mod_path || !init || !start || !start_custom || !advance || !state || !select_object ||
        !clear_selection || !unit_request || !input || !sidebar || !structure) {
        fprintf(stderr, "missing CNC_* exports\n");
        return 1;
    }
    unsigned int api = version(0x102);
    printf("# oracle dll_api=0x%x clock_hooks=%d object_struct=%u\n", api, hooks, (unsigned)sizeof(CNCObjectStruct));
    if (api != 0x102) {
        fprintf(stderr, "unexpected DLL API version 0x%x (driver mirrors 0x102)\n", api);
        return 1;
    }

    /*
     * CNC_Init registers CCLOCAL.MIX etc. before any content directory is
     * set; a mod path is the only search path it honours at that point.
     */
    add_mod_path(content);
    init("", on_event);
    printf("# after CNC_Init: rand=%08x/%u\n", (unsigned)rand_state, (unsigned)rand_calls);
    if (custom) {
        /* A single-player game; build level 1 (the INI's own rules apply). */
        if (!start_custom(content, custom_dir, custom_name, 1, false)) {
            fprintf(stderr, "CNC_Start_Custom_Instance failed for %s%s.INI\n", custom_dir, custom_name);
            return 1;
        }
        printf("# started %s (custom)\n", custom_name);
    } else {
        /* build_level is ignored for campaign maps; -1 = no sabotaged structure. */
        if (!start(scenario, variation, direction, 1, faction, "GAME_NORMAL", content, -1, name)) {
            fprintf(stderr, "CNC_Start_Instance_Variation failed\n");
            return 1;
        }
        printf("# started %s (scenario %d, direction %d, variation %d, %s)\n", name, scenario, direction,
               variation, faction);
    }

    unsigned int buffer_size = 8 * 1024 * 1024;
    unsigned char *buffer = (unsigned char *)malloc(buffer_size);

    /*
     * The shroud export covers the playable area plus a one-cell border, the
     * same rectangle as the static map export, whose header gives its width
     * (CNCMapDataStruct: MapCellX, MapCellY, MapCellWidth, MapCellHeight).
     */
    memset(buffer, 0, buffer_size);
    if (!state(GAME_STATE_STATIC_MAP, 0, buffer, buffer_size)) {
        fprintf(stderr, "CNC_Get_Game_State(STATIC_MAP) failed\n");
        return 1;
    }
    int shroud_width = ((int *)buffer)[2];
    /*
     * The Remaster's Set_Tactical_Position always puts the view at the map's
     * top-left corner, so a click is measured in pixels (24 per cell) from
     * there, with no tab bar above it.
     */
    /* The export's rectangle has a one-cell border round the playable area. */
    int map_x = ((int *)buffer)[0] + 1;
    int map_y = ((int *)buffer)[1] + 1;
    int next_command = 0;
    for (int tick = 0; tick <= ticks; tick++) {
        event_tick = tick;
        /* The commands given after the previous tick's line. */
        while (tick > 0 && next_command < command_count && commands[next_command].tick == tick - 1) {
            Command *c = &commands[next_command++];
            if (strcmp(c->verb, "select") == 0) {
                select_object(0, c->kind, c->id);
            } else if (strcmp(c->verb, "clear") == 0) {
                clear_selection(0);
            } else if (strcmp(c->verb, "guard") == 0) {
                unit_request(INPUT_UNIT_GUARD_MODE, 0);
            } else if (strcmp(c->verb, "stop") == 0) {
                unit_request(INPUT_UNIT_STOP, 0);
            } else if (strcmp(c->verb, "scatter") == 0) {
                unit_request(INPUT_UNIT_SCATTER, 0);
            } else if (strcmp(c->verb, "build") == 0) {
                sidebar(SIDEBAR_REQUEST_START_CONSTRUCTION, 0, c->kind, c->id, 0, 0);
            } else if (strcmp(c->verb, "hold") == 0) {
                sidebar(SIDEBAR_REQUEST_HOLD_CONSTRUCTION, 0, c->kind, c->id, 0, 0);
            } else if (strcmp(c->verb, "cancel") == 0) {
                sidebar(SIDEBAR_REQUEST_CANCEL_CONSTRUCTION, 0, c->kind, c->id, 0, 0);
            } else if (strcmp(c->verb, "placing") == 0) {
                sidebar(SIDEBAR_REQUEST_START_PLACEMENT, 0, c->kind, c->id, 0, 0);
            } else if (strcmp(c->verb, "place") == 0) {
                /*
                 * The DLL counts the cell from the corner of the playable
                 * area's one-cell border (DLLExportClass::Place).
                 */
                short x = (short)(c->cell % 64 - (map_x - 1));
                short y = (short)(c->cell / 64 - (map_y - 1));
                sidebar(SIDEBAR_REQUEST_PLACE, 0, c->kind, c->id, x, y);
            } else if (strcmp(c->verb, "repair") == 0) {
                structure(INPUT_STRUCTURE_REPAIR, 0, c->id);
            } else if (strcmp(c->verb, "sell") == 0 && c->kind == DLL_BUILDING) {
                structure(INPUT_STRUCTURE_SELL, 0, c->id);
            } else if (strcmp(c->verb, "sell") == 0) {
                /* sell wall CELL: a sell click on the cell's centre. */
                int px = (c->id % 64 - map_x) * 24 + 12;
                int py = (c->id / 64 - map_y) * 24 + 12;
                input(INPUT_REQUEST_SELL_AT_POSITION, 0, 0, px, py, 0, 0);
            } else if (strcmp(c->verb, "move") == 0 ||
                       (strcmp(c->verb, "fire") == 0 && c->kind == 0)) {
                int px = (c->id % 64 - map_x) * 24 + 12;
                int py = (c->id / 64 - map_y) * 24 + 12;
                int ctrl = strcmp(c->verb, "fire") == 0;
                if (ctrl) {
                    input(INPUT_REQUEST_SPECIAL_KEYS, INPUT_SPECIAL_KEY_CTRL, 0, 0, 0, 0, 0);
                }
                input(INPUT_REQUEST_COMMAND_AT_POSITION, 0, 0, px, py, 0, 0);
                if (ctrl) {
                    input(INPUT_REQUEST_SPECIAL_KEYS, 0, 0, 0, 0, 0, 0);
                }
            } else if (strcmp(c->verb, "click") == 0 || strcmp(c->verb, "fire") == 0) {
                /*
                 * click KIND ID: a left click where the object is drawn (its
                 * centre, raised by its altitude).
                 */
                memset(buffer, 0, buffer_size);
                if (!state(GAME_STATE_LAYERS, 0, buffer, buffer_size)) {
                    fprintf(stderr, "CNC_Get_Game_State(LAYERS) failed at tick %d\n", tick);
                    return 1;
                }
                CNCObjectListStruct *list = (CNCObjectListStruct *)buffer;
                int found = 0;
                for (int i = 0; i < list->Count && !found; i++) {
                    CNCObjectStruct *o = &list->Objects[i];
                    if (o->Type == c->kind && o->ID == c->id) {
                        int px = o->CenterCoordX * 24 / 256 - map_x * 24;
                        int py = (o->CenterCoordY - o->Altitude) * 24 / 256 - map_y * 24;
                        int ctrl = strcmp(c->verb, "fire") == 0;
                        if (ctrl) {
                            input(INPUT_REQUEST_SPECIAL_KEYS, INPUT_SPECIAL_KEY_CTRL, 0, 0, 0, 0, 0);
                        }
                        input(INPUT_REQUEST_COMMAND_AT_POSITION, 0, 0, px, py, 0, 0);
                        if (ctrl) {
                            input(INPUT_REQUEST_SPECIAL_KEYS, 0, 0, 0, 0, 0, 0);
                        }
                        found = 1;
                    }
                }
                if (!found) {
                    fprintf(stderr, "tick %d: no %d %d to click\n", tick, c->kind, c->id);
                }
            }
        }
        if (tick > 0 && !advance(0)) {
            printf("# advance returned false at tick %d (game over)\n", tick);
            break;
        }
        if (tick % every != 0 && tick != ticks) {
            continue;
        }
        memset(buffer, 0, buffer_size);
        if (!state(GAME_STATE_LAYERS, 0, buffer, buffer_size)) {
            fprintf(stderr, "CNC_Get_Game_State(LAYERS) failed at tick %d\n", tick);
            return 1;
        }
        CNCObjectListStruct *list = (CNCObjectListStruct *)buffer;
        fnv = 0xcbf29ce484222325ull;
        int roots = 0;
        for (int i = 0; i < list->Count; i++) {
            CNCObjectStruct *o = &list->Objects[i];
            /* One draw call per sub-shape; keep the first record of each object. */
            int seen = 0;
            for (int j = i - 1; j >= 0 && !seen; j--) {
                seen = list->Objects[j].CNCInternalObjectPointer == o->CNCInternalObjectPointer;
            }
            if (seen) {
                continue;
            }
            roots++;
            int fields[] = {o->Type, o->ID, o->Owner, o->CenterCoordX, o->CenterCoordY, o->Strength, o->ShapeIndex};
            fnv_bytes(o->TypeName, strnlen(o->TypeName, sizeof(o->TypeName)));
            fnv_bytes(fields, sizeof(fields));
            if (objects) {
                const char *type = (o->Type >= 0 && o->Type < 10) ? TYPE_NAMES[o->Type] : "?";
                printf("  %s %s id=%d owner=%d center=%u,%u strength=%d shape=%u\n", type, o->TypeName, o->ID,
                       o->Owner, o->CenterCoordX, o->CenterCoordY, o->Strength, o->ShapeIndex);
            }
            if (o->Type == dump_kind && o->ID == dump_id && o->CNCInternalObjectPointer) {
                /* The game object itself: the DLL shares this process. */
                const unsigned char *raw = (const unsigned char *)o->CNCInternalObjectPointer;
                printf("# dump %s %d:", TYPE_NAMES[dump_kind], dump_id);
                for (int b = 0; b < dump_bytes; b++) {
                    printf("%02x", raw[b]);
                }
                printf("\n");
            }
        }
        uint64_t objects_digest = fnv;

        /*
         * The player's shroud over the playable area plus a one-cell border,
         * row by row: mapped and visible flags, and the shadow icon of cells
         * that are visible but not mapped.
         */
        memset(buffer, 0, buffer_size);
        if (!state(GAME_STATE_SHROUD, 0, buffer, buffer_size)) {
            fprintf(stderr, "CNC_Get_Game_State(SHROUD) failed at tick %d\n", tick);
            return 1;
        }
        CNCShroudStruct *shroud = (CNCShroudStruct *)buffer;
        if (show_shroud) {
            /* The rows are the playable width plus a border; find it from the count. */
            int width = shroud_width;
            for (int i = 0; i < shroud->Count; i += width) {
                char row[MAP_ROW + 1];
                int n = 0;
                for (int x = 0; x < width && i + x < shroud->Count && n < MAP_ROW; x++) {
                    CNCShroudEntryStruct *e = &shroud->Entries[i + x];
                    row[n++] = e->IsMapped ? '#' : (e->ShadowIndex >= 0 ? (char)('a' + e->ShadowIndex) : '.');
                }
                row[n] = 0;
                printf("  shroud %s\n", row);
            }
        }
        int mapped = 0, visible = 0;
        fnv = 0xcbf29ce484222325ull;
        for (int i = 0; i < shroud->Count; i++) {
            CNCShroudEntryStruct *e = &shroud->Entries[i];
            mapped += e->IsMapped != 0;
            visible += e->IsVisible != 0;
            unsigned char bytes[3] = {(unsigned char)(e->IsMapped != 0), (unsigned char)(e->IsVisible != 0),
                                      (unsigned char)e->ShadowIndex};
            fnv_bytes(bytes, sizeof(bytes));
        }

        printf("tick %d objects=%d rand=%08x/%u sim_random=%u shroud=%d/%d/%08x digest=%016llx\n", tick, roots,
               (unsigned)rand_state, (unsigned)rand_calls, (unsigned)(*sim_rand_index & 0xFF), mapped, visible,
               (unsigned)(fnv ^ (fnv >> 32)), (unsigned long long)objects_digest);
        fflush(stdout); /* so ORACLE_TRACE_RAND lines interleave with the ticks */
        fflush(stdout);
    }
    return 0;
}
