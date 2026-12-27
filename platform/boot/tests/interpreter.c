/* Run trusted, local theme tests with upstream Plymouth's script interpreter. */
#include <stdio.h>
#include "script-parse.h"
#include "script-execute.h"
#include "script-object.h"

int errors;
int main(int argc, char **argv) {
    script_state_t *vm = script_state_new(NULL);
    for (int i = 1; i < argc; ++i) {
        script_op_t *program = script_parse_file(argv[i]);
        if (!program) return 2;
        script_return_t result = script_execute(vm, program);
        script_obj_unref(result.object);
        if (errors) return 3;
    }
    double failures = script_obj_hash_get_number(vm->global, "failures");
    printf("Plymouth interpreter: %g failed assertions\n", failures);
    return failures != 0;
}
