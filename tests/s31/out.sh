# Runs tests/s31/out.kei once for each way of waiting. The two lines are read
# from a pipe before the program gets what it waits for.
$KEI build tests/s31/out.kei -o $T/out > $T/log 2>&1 || { cat $T/log; exit 9; }
cd $T || exit 9
for how in sleep receive task input child accept read; do
  rm -f go p
  mkfifo p
  for i in 1 2 3 4 5 6 7 8; do [ -e go ] && echo go && break; sleep 0.5; done | ./out $how > p &
  [ $how != read ] || ./out send > /dev/null &
  exec 3< p
  read -r a <&3
  read -r b <&3
  : > go
  # the program can end, and reset the connection, before this has it
  [ $how != accept ] || ./out connect > /dev/null
  read -r c <&3
  exec 3<&-
  wait
  echo "$how: $a, $b, $c"
done
