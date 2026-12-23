library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity blinky is
  generic (LAST : natural := 5);
  port (
    clk_i : in  std_logic;
    rst_i : in  std_logic;
    en_i  : in  std_logic;
    q_o   : out std_logic_vector(3 downto 0)
  );
end entity blinky;

architecture rtl of blinky is
  type state_t is (IDLE, RUN, DONE);
  type pair_t is record
    valid : std_logic;
    level : unsigned(1 downto 0);
  end record;
  type rows_t is array (0 to 1) of std_logic_vector(7 downto 0);
  signal state_s : state_t;
  signal cnt_s   : unsigned(3 downto 0);
  signal left_s  : integer range -8 to 7 := -3;
  signal pair_s  : pair_t;
  signal rows_s  : rows_t := (x"a5", x"5a");
  signal busy_s  : boolean;
begin

  main : process (clk_i)
  begin
    if rising_edge(clk_i) then
      if rst_i = '1' then
        state_s <= IDLE;
        cnt_s   <= (others => '0');
      else
        case state_s is
          when IDLE =>
            if en_i = '1' then
              state_s <= RUN;
            end if;
          when RUN =>
            cnt_s <= cnt_s + 1;
            if cnt_s = LAST then
              state_s <= DONE;
            end if;
          when DONE =>
            state_s <= IDLE;
        end case;
      end if;
    end if;
  end process main;

  q_o          <= std_logic_vector(cnt_s);
  pair_s.valid <= en_i and not rst_i;
  pair_s.level <= cnt_s(1 downto 0);
  busy_s       <= state_s /= IDLE;

  echo_gen : for i in 0 to 1 generate
    signal bit_s : std_logic;
  begin
    bit_s <= cnt_s(i);
  end generate echo_gen;

end architecture rtl;
