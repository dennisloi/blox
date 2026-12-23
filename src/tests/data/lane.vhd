library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity lane is
  generic (
    WIDTH : natural;
    STEP  : natural := 3
  );
  port (
    clk_i  : in    std_logic;
    on_i   : in    std_logic := '1';
    data_i : in    std_logic_vector(WIDTH - 1 downto 0);
    more_i : in    unsigned(WIDTH - 1 downto 0);
    sum_o  : out   unsigned(WIDTH - 1 downto 0);
    last_o : out   std_logic;
    spare_o : out  std_logic
  );
end entity lane;

architecture rtl of lane is
  constant TOP : unsigned(WIDTH - 1 downto 0) := (others => '1');
  signal sum_s, old_s : unsigned(WIDTH - 1 downto 0) := (others => '0');
begin
  main : process (clk_i) is
    variable next_v : unsigned(WIDTH - 1 downto 0);
  begin
    if rising_edge(clk_i) then
      if on_i = '1' then
        next_v := sum_s + unsigned(data_i) + more_i + STEP;
        sum_s  <= next_v;
        old_s  <= sum_s;
      end if;
    end if;
  end process main;

  sum_o   <= sum_s;
  last_o  <= '1' when old_s(WIDTH - 1 downto WIDTH - 2) = TOP(1 downto 0) else '0';
  spare_o <= old_s(0);
end architecture rtl;
