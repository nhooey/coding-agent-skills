# `skill-tests [python | shell | SKILL ...]`: each language's tests with its
# own tool — pytest for test_*.py, bash for each test_*.sh and bats for *.bats
# — under tests/; or only one language's; or only the named skills' under
# tests/. A selection that runs no test fails. `skills-dev test` and the
# python-tests and shell-tests checks all run it.

cd "${PRJ_ROOT:-$PWD}"
language=
folders=(tests)
if [ $# -eq 1 ] && { [ "$1" = python ] || [ "$1" = shell ]; }; then
	language=$1
elif [ $# -gt 0 ]; then
	folders=()
	for skill in "$@"; do
		case $skill in
		python | shell)
			echo "skill-tests: $skill is a language, which goes alone" >&2
			exit 2
			;;
		"" | . | .. | */*)
			echo "skill-tests: $skill: not a skill" >&2
			exit 2
			;;
		esac
		if [ ! -d "skills/$skill" ] || [ ! -d "tests/$skill" ]; then
			echo "skill-tests: $skill: no skills/$skill with tests in tests/$skill" >&2
			exit 2
		fi
		folders+=("tests/$skill")
	done
fi
python_tests=()
shell_tests=()
bats_tests=()
if [ "$language" != shell ]; then
	mapfile -t python_tests < <(find "${folders[@]}" -name 'test_*.py' | sort)
fi
if [ "$language" != python ]; then
	mapfile -t shell_tests < <(find "${folders[@]}" -name 'test_*.sh' | sort)
	mapfile -t bats_tests < <(find "${folders[@]}" -name '*.bats' | sort)
fi
if [ $((${#python_tests[@]} + ${#shell_tests[@]} + ${#bats_tests[@]})) -eq 0 ]; then
	echo "skill-tests: no ${language:+$language }tests in ${folders[*]}" >&2
	exit 1
fi
status=0
if [ ${#python_tests[@]} -gt 0 ]; then
	pytest -q -p no:cacheprovider -n "${NIX_BUILD_CORES:-auto}" --durations=10 "${python_tests[@]}" || status=1
fi
for test in "${shell_tests[@]}"; do
	echo "==== $test"
	bash "$test" </dev/null || status=1
done
if [ ${#bats_tests[@]} -gt 0 ]; then
	bats "${bats_tests[@]}" </dev/null || status=1
fi
exit "$status"
